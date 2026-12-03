//! A central editor tab for run configurations. Running instances retain their launch snapshot.
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use gpui::i18n::translate;
use gpui::{Action as _, Entity, EventEmitter, Focusable, Subscription, Task, WeakEntity};
use language::Buffer;
use project::{Project, TaskSourceKind, WorktreeId, task_store::TaskSettingsLocation};
use serde_json::{Value, json};
use task::{BeforeLaunch, DebugScenario, LaunchStep, TaskTemplate};
use ui::{
    ContextMenu, PopoverMenu, Switch, SwitchLabelPosition, ToggleState, Toggleable, Tooltip,
    prelude::*,
};
use ui_input::{ErasedEditorEvent, InputField};
use util::ResultExt;
use workspace::{
    Item, Workspace,
    item::{ItemEvent, SaveOptions},
    notifications::DetachAndPromptErr,
};

#[derive(Clone)]
pub(super) enum Configuration {
    Task(TaskTemplate),
    Debug(DebugScenario),
}

impl Configuration {
    fn value(&self) -> Result<Value> {
        match self {
            Self::Task(task) => Ok(serde_json::to_value(task)?),
            Self::Debug(scenario) => Ok(serde_json::to_value(scenario)?),
        }
    }
    fn file_name(&self) -> &'static str {
        match self {
            Self::Task(_) => "tasks.json",
            Self::Debug(_) => "debug.json",
        }
    }
    fn label(&self) -> &str {
        match self {
            Self::Task(task) => &task.label,
            Self::Debug(scenario) => &scenario.label,
        }
    }
    fn entry_key(&self) -> &'static str {
        match self {
            Self::Task(_) => "command",
            Self::Debug(scenario) if scenario.config.get("mainClass").is_some() => "mainClass",
            Self::Debug(scenario) if scenario.config.get("module").is_some() => "module",
            Self::Debug(_) => "program",
        }
    }
}

pub(super) struct RunConfiguration {
    configuration: Configuration,
    workspace: WeakEntity<Workspace>,
    configuration_path: Option<project::ProjectPath>,
    launch_context: task::TaskContext,
    buffer: Option<Entity<Buffer>>,
    path: PathBuf,
    original: Option<Value>,
    label: Entity<InputField>,
    tab_title: Entity<InputField>,
    command: Entity<InputField>,
    arguments: Vec<Entity<InputField>>,
    arguments_as_string: bool,
    literal_args: bool,
    cwd: Entity<InputField>,
    java_module: Entity<InputField>,
    java_main_class: Entity<InputField>,
    java_candidates: Vec<(PathBuf, project::java_launch::MainClass)>,
    java_loading: bool,
    java_discovery: Option<Task<()>>,
    java_source_file: Option<PathBuf>,
    environment: Vec<(Entity<InputField>, Entity<InputField>)>,
    before_launch: usize,
    steps: Vec<StepFields>,
    vm_arguments: Entity<InputField>,
    spring_profiles: Entity<InputField>,
    maven_profiles: Entity<InputField>,
    spring_arguments: Entity<InputField>,
    advanced: bool,
    parallel: bool,
    revision: u64,
    dirty: bool,
    saving: bool,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

struct StepFields {
    command: Entity<InputField>,
    args: Vec<Entity<InputField>>,
    cwd: Entity<InputField>,
}

fn field(
    value: &str,
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputField> {
    cx.new(|cx| {
        let field = InputField::new(window, cx, placeholder);
        field
            .editor()
            .set_placeholder_text(translate(cx, placeholder), window, cx);
        cx.observe_global_in::<gpui::i18n::InterfaceLocale>(
            window,
            move |field: &mut InputField, window, cx| {
                field
                    .editor()
                    .set_placeholder_text(translate(cx, placeholder), window, cx);
            },
        )
        .detach();
        field.set_text(value, window, cx);
        field
    })
}

fn argument_values(value: &Value) -> Vec<String> {
    if let Some(value) = value.as_str() {
        vec![value.to_owned()]
    } else {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect()
    }
}

impl RunConfiguration {
    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.revision += 1;
        self.error = None;
        cx.emit(ItemEvent::Edit);
        cx.notify();
    }

    fn observe_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        let fields = [
            &self.label,
            &self.tab_title,
            &self.command,
            &self.cwd,
            &self.java_module,
            &self.java_main_class,
            &self.vm_arguments,
            &self.spring_profiles,
            &self.maven_profiles,
            &self.spring_arguments,
        ]
        .into_iter()
        .chain(self.arguments.iter())
        .chain(
            self.environment
                .iter()
                .flat_map(|(name, value)| [name, value]),
        )
        .chain(self.steps.iter().flat_map(|step| {
            [&step.command, &step.cwd]
                .into_iter()
                .chain(step.args.iter())
        }));
        for field in fields {
            let this = cx.weak_entity();
            self._subscriptions
                .push(field.read(cx).editor().clone().subscribe(
                    Box::new(move |event, _, cx| {
                        if event == ErasedEditorEvent::BufferEdited {
                            this.update(cx, |this, cx| {
                                if this.buffer.is_some() {
                                    this.mark_dirty(cx);
                                }
                            })
                            .log_err();
                        }
                    }),
                    window,
                    cx,
                ));
        }
    }

    fn is_maven_run(&self, cx: &App) -> bool {
        matches!(self.configuration, Configuration::Task(_))
            && self
                .arguments
                .iter()
                .any(|field| field.read(cx).text(cx) == "spring-boot:run")
    }

    fn is_java_run(&self, cx: &App) -> bool {
        self.is_maven_run(cx)
            || matches!(&self.configuration, Configuration::Task(task) if task.java.is_some())
    }

    fn refresh_java_classes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_java_run(cx) {
            return;
        }
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let project = workspace.read(cx).project().read(cx);
        let Some(id) = self
            .configuration_path
            .as_ref()
            .map(|path| path.worktree_id)
        else {
            return;
        };
        let Some(tree) = project.worktree_for_id(id, cx) else {
            return;
        };
        let root = tree.read(cx).abs_path();
        let module = self.java_module.read(cx).text(cx);
        let module =
            task::substitute_variables_in_str(&module, &self.launch_context).unwrap_or(module);
        let selected = util::paths::normalize_path(&root.join(module));
        let directories = project
            .detected_projects(cx)
            .into_iter()
            .filter(|detected| {
                detected.worktree_id == id
                    && detected
                        .kinds
                        .contains(&project::development_environment::ProjectKind::Maven)
            })
            .map(|detected| root.join(detected.path.as_std_path()))
            .collect::<Vec<_>>();
        let fs = project.fs().clone();
        let source = self.java_source_file.take();
        self.java_loading = true;
        self.java_candidates.clear();
        let discover = cx.background_spawn(async move {
            let selected = if let Some(source) = source {
                project::java_launch::nearest_module(&fs, &source, &root).await?
            } else {
                selected
            };
            let manifest = selected.join("pom.xml");
            let aggregator = fs.is_file(&manifest).await
                && project::launch_preparation::maven_is_aggregator(
                    &project::java_launch::read_source(&fs, &manifest).await?,
                )?;
            let directories = if aggregator {
                directories
                    .into_iter()
                    .filter(|directory| directory.starts_with(&selected))
                    .collect()
            } else {
                vec![selected]
            };
            let mut candidates = Vec::new();
            for module in directories {
                for candidate in project::java_launch::main_classes(&fs, &module).await? {
                    candidates.push((module.clone(), candidate));
                }
            }
            anyhow::Ok(candidates)
        });
        self.java_discovery = Some(cx.spawn_in(window, async move |this, cx| {
            let result = discover.await;
            this.update_in(cx, |this, window, cx| {
                this.java_loading = false;
                match result {
                    Ok(candidates) => {
                        if this.java_main_class.read(cx).text(cx).trim().is_empty() {
                            let classes = candidates
                                .iter()
                                .map(|(_, class)| class.clone())
                                .collect::<Vec<_>>();
                            if let Some(preferred) = project::java_launch::preferred_main(&classes)
                                && let Some((module, _)) =
                                    candidates.iter().find(|(_, class)| class == preferred)
                            {
                                this.java_module.update(cx, |field, cx| {
                                    field.set_text(&module.to_string_lossy(), window, cx)
                                });
                                this.java_main_class.update(cx, |field, cx| {
                                    field.set_text(&preferred.name, window, cx)
                                });
                            }
                        }
                        let selected_main = this.java_main_class.read(cx).text(cx);
                        if let Some((module, _)) = candidates
                            .iter()
                            .find(|(_, class)| class.name == selected_main)
                        {
                            this.java_module.update(cx, |field, cx| {
                                field.set_text(&module.to_string_lossy(), window, cx)
                            });
                        }
                        this.java_candidates = candidates;
                    }
                    Err(error) => {
                        this.error = Some(format!(
                            "{}: {error:#}. {}",
                            translate(cx, "Could not detect Java entry points"),
                            translate(cx, "You can enter the main class manually.")
                        ))
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    fn load_maven_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.configuration, Configuration::Task(_)) && !self.literal_args {
            self.literal_args = self.arguments.iter().all(|field| {
                let value = field.read(cx).text(cx);
                !value
                    .chars()
                    .any(|c| c.is_whitespace() || "\"'$`;&|<>()".contains(c))
            });
        }
        if !self.is_maven_run(cx) {
            return;
        }
        let mut args = std::mem::take(&mut self.arguments).into_iter();
        while let Some(arg) = args.next() {
            let value = arg.read(cx).text(cx);
            if let Some(main) = value.strip_prefix("-Dspring-boot.run.main-class=") {
                self.java_main_class
                    .update(cx, |field, cx| field.set_text(main, window, cx));
            } else if let Some(profile) = value.strip_prefix("-Dspring-boot.run.profiles=") {
                self.spring_profiles
                    .update(cx, |field, cx| field.set_text(profile, window, cx));
            } else if let Some(arguments) = value.strip_prefix("-Dspring-boot.run.arguments=") {
                self.spring_arguments
                    .update(cx, |field, cx| field.set_text(arguments, window, cx));
            } else if let Some(arguments) = value.strip_prefix("-Dspring-boot.run.jvmArguments=") {
                self.vm_arguments
                    .update(cx, |field, cx| field.set_text(arguments, window, cx));
            } else if value == "-P" {
                if let Some(profile) = args.next() {
                    let value = profile.read(cx).text(cx);
                    self.maven_profiles
                        .update(cx, |field, cx| field.set_text(&value, window, cx));
                } else {
                    self.arguments.push(arg);
                }
            } else if let Some(profile) = value.strip_prefix("-P") {
                self.maven_profiles
                    .update(cx, |field, cx| field.set_text(profile, window, cx));
            } else {
                self.arguments.push(arg);
            }
        }
    }

    fn browse_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = translate(cx, "Select application working directory");
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(title.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = prompt.await??.and_then(|paths| paths.into_iter().next()) {
                this.update_in(cx, |this, window, cx| {
                    this.cwd.update(cx, |field, cx| {
                        field.set_text(&path.to_string_lossy(), window, cx)
                    });
                })?;
            }
            anyhow::Ok(())
        })
        .detach_and_prompt_err(
            translate(cx, "Could not select working directory"),
            window,
            cx,
            |_, _, _| None,
        );
    }

    fn save_and_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = match self.changes(cx) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let is_debug = matches!(self.configuration, Configuration::Debug(_));
        let save = self.persist(window, cx);
        let workspace = self.workspace.clone();
        let path = self.path.clone();
        let launch_context = self.launch_context.clone();
        let worktree = self
            .configuration_path
            .as_ref()
            .map(|path| path.worktree_id);
        cx.spawn_in(window, async move |_, cx| {
            save.await?;
            let contexts = workspace
                .update_in(cx, |workspace, window, cx| {
                    tasks_ui::task_contexts(workspace, window, cx)
                })?
                .await;
            let mut context = worktree
                .and_then(|id| contexts.task_context_for_worktree_id(id))
                .or_else(|| contexts.active_context())
                .cloned()
                .unwrap_or_default();
            // Editing a configuration opens a new tab. Retain the source file's variables
            // instead of interpreting "current file" as the configuration page itself.
            for (name, value) in launch_context.task_variables.iter() {
                if context.task_variables.get(name).is_none() {
                    context.task_variables.insert(name.clone(), value.clone());
                }
            }
            for (name, value) in launch_context.project_env {
                context.project_env.entry(name).or_insert(value);
            }
            workspace.update_in(cx, |workspace, window, cx| {
                if is_debug {
                    workspace.start_debug_session(
                        serde_json::from_value(value)?,
                        context.into(),
                        None,
                        worktree.or_else(|| contexts.worktree()),
                        window,
                        cx,
                    );
                } else {
                    let project_path = workspace.project().read(cx).find_project_path(&path, cx);
                    workspace.schedule_task(
                        TaskSourceKind::for_task_file(&TaskSettingsLocation::for_file(
                            &path,
                            project_path.as_ref(),
                        )),
                        &serde_json::from_value(value)?,
                        &context,
                        false,
                        window,
                        cx,
                    );
                }
                anyhow::Ok(())
            })??;
            anyhow::Ok(())
        })
        .detach_and_prompt_err(
            translate(cx, "Could not start configuration"),
            window,
            cx,
            |_, _, _| None,
        );
    }

    fn open_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let save = if self.dirty {
            self.persist(window, cx)
        } else {
            Task::ready(Ok(()))
        };
        let path = self.path.clone();
        let workspace = self.workspace.clone();
        cx.spawn_in(window, async move |_, cx| {
            save.await?;
            workspace
                .update_in(cx, |workspace, window, cx| {
                    workspace.open_abs_path(path, workspace::OpenOptions::default(), window, cx)
                })?
                .await?;
            anyhow::Ok(())
        })
        .detach_and_prompt_err(
            translate(cx, "Could not open source configuration"),
            window,
            cx,
            |_, _, _| None,
        );
    }

    pub(super) fn open(
        workspace: WeakEntity<Workspace>,
        configuration: Configuration,
        source: Option<TaskSourceKind>,
        worktree: Option<WorktreeId>,
        launch_context: task::TaskContext,
        window: &mut Window,
        cx: &mut App,
    ) {
        let result = workspace.update(cx, |workspace, cx| {
            let project = workspace.project().clone();
            let saved_source = source.as_ref().filter(|kind| super::run_menu::is_saved(kind));
            let root = match source.as_ref() {
                Some(TaskSourceKind::Worktree { id, .. }) => Some(*id),
                _ => worktree.or_else(|| project.read(cx).visible_worktrees(cx).next().map(|tree| tree.read(cx).id())),
            };
            let path = match saved_source {
                Some(TaskSourceKind::AbsPath { abs_path, .. }) => abs_path.clone(),
                Some(TaskSourceKind::Worktree { id, directory_in_worktree, .. }) if directory_in_worktree.as_unix_str().ends_with(".lineloft") => {
                    workspace.absolute_path_of_worktree(*id, cx).context("Project folder is no longer open")?.join(directory_in_worktree.as_std_path()).join(configuration.file_name())
                }
                _ => workspace.absolute_path_of_worktree(root.context("Open a project folder before creating a configuration")?, cx).context("Project folder is no longer open")?.join(paths::local_settings_folder_name()).join(configuration.file_name()),
            };
            let existing_items = workspace.items_of_type::<Self>(cx).collect::<Vec<_>>();
            for item in existing_items {
                let existing = item.read(cx);
                if existing.path == path && existing.original.as_ref().and_then(|value| value["label"].as_str()).unwrap_or_else(|| existing.configuration.label()) == configuration.label() {
                    workspace.activate_item(&item, true, true, window, cx);
                    return Ok(());
                }
            }
            let value = configuration.value()?;
            let configuration_path = project.read(cx).find_project_path(&path, cx).or_else(|| root.map(|worktree_id| project::ProjectPath {
                worktree_id, path: util::rel_path::RelPath::empty_arc(),
            }));
            let new = saved_source.is_none() || source.as_ref().is_some_and(|kind| matches!(kind, TaskSourceKind::Worktree { directory_in_worktree, .. } if directory_in_worktree.as_unix_str().ends_with(".vscode")));
            let view = cx.new(|cx| {
                let label = field(if configuration.label().is_empty() { "New Configuration" } else { configuration.label() }, "Configuration name", window, cx);
                let initial_title = if new && source.is_some() { "" } else { value["tab_title"].as_str().unwrap_or_default() };
                let tab_title = field(initial_title, "Use configuration name", window, cx);
                let command = field(value[configuration.entry_key()].as_str().unwrap_or_default(), "Command / entry point", window, cx);
                let cwd = field(value["cwd"].as_str().unwrap_or_default(), "Use project directory", window, cx);
                let arguments = argument_values(&value["args"]).iter().map(|value| field(value, "Argument", window, cx)).collect();
                let environment = value["env"].as_object().into_iter().flatten().map(|(name, value)| (field(name, "Name", window, cx), field(value.as_str().unwrap_or_default(), "Value", window, cx))).collect();
                let preparation: BeforeLaunch = value.get("before_launch").cloned().map(serde_json::from_value).transpose().unwrap_or_default().unwrap_or_default();
                let before_launch = match preparation { BeforeLaunch::Automatic => 0, BeforeLaunch::Disabled => 1, BeforeLaunch::Custom { .. } => 2 };
                let steps = match preparation { BeforeLaunch::Custom { steps } => steps.into_iter().map(|step| StepFields { command: field(&step.command, "Command", window, cx), cwd: field(step.cwd.as_deref().unwrap_or_default(), "Use application working directory", window, cx), args: step.args.iter().map(|arg| field(arg, "Argument", window, cx)).collect() }).collect(), _ => Vec::new() };
                let java_source_file = value["java"]["source_file"].as_str().and_then(|source| task::substitute_variables_in_str(source, &launch_context)).map(PathBuf::from);
                let captured_class = java_source_file.as_ref().and_then(|_| launch_context.task_variables.get(&task::VariableName::Custom("java_class_name".into()))).map(|class| {
                    let package = launch_context.task_variables.get(&task::VariableName::Custom("java_package_name".into())).unwrap_or_default();
                    if package.is_empty() { class.to_owned() } else { format!("{package}.{class}") }
                });
                let mut form = Self {
                    parallel: value["allow_concurrent_runs"].as_bool().unwrap_or(false), revision: 0,
                    arguments_as_string: value["args"].is_string(), literal_args: value["literal_args"].as_bool().unwrap_or(false),
                    vm_arguments: field(value["vmArgs"].as_str().unwrap_or_default(), "For example: -Xmx1g", window, cx),
                    spring_profiles: field("", "For example: dev", window, cx),
                    maven_profiles: field("", "For example: local", window, cx),
                    spring_arguments: field("", "For example: --server.port=8080", window, cx),
                    configuration, workspace: workspace.weak_handle(), configuration_path, launch_context, buffer: None, path: path.clone(), original: None,
                    label, tab_title, command, arguments, cwd, environment, before_launch, steps,
                    java_module: field(value["java"]["module"].as_str().or_else(|| value["cwd"].as_str()).unwrap_or_default(), "Application module (not the working directory)", window, cx),
                    java_main_class: field(value["java"]["main_class"].as_str().or(captured_class.as_deref()).unwrap_or_default(), "Detect automatically or enter a fully qualified class", window, cx),
                    java_candidates: Vec::new(), java_loading: false, java_discovery: None, java_source_file,
                    advanced: false, dirty: new, saving: false, error: None, _subscriptions: Vec::new(),
                };
                form.load_maven_fields(window, cx);
                form.observe_fields(window, cx);
                form

            });
            workspace.add_item_to_active_pane(Box::new(view.clone()), None, true, window, cx);
            view.update(cx, |view, cx| { view.load(new, project, window, cx); cx.defer_in(window, |view, window, cx| view.refresh_java_classes(window, cx)); });
            Ok(())
        });
        Task::ready(result.and_then(|result: Result<()>| result)).detach_and_prompt_err(
            translate(cx, "Could not open run configuration"),
            window,
            cx,
            |_, _, _| None,
        );
    }

    fn load(
        &mut self,
        new: bool,
        project: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.path.clone();
        let original_label = self.configuration.label().to_string();
        cx.spawn_in(window, async move |this, cx| {
            let (tree, relative) = project
                .update(cx, |project, cx| {
                    project.find_or_create_worktree(&path, false, cx)
                })
                .await?;
            let buffer = project
                .update(cx, |project, cx| {
                    project.open_buffer((tree.read(cx).id(), relative), cx)
                })
                .await?;
            let content = buffer.read_with(cx, |buffer, _| buffer.text());
            let original = if new {
                None
            } else {
                Some(
                    find_configuration(&content, &original_label)?
                        .context("Configuration changed or was removed. Reopen it from Run.")?
                        .1,
                )
            };
            this.update(cx, |this, cx| {
                this.original = original;
                this.buffer = Some(buffer);
                cx.notify();
            })?;
            anyhow::Ok(())
        })
        .detach_and_prompt_err(
            translate(cx, "Could not load run configuration"),
            window,
            cx,
            |_, _, _| None,
        );
    }

    fn suggested_tab_title(&self, cx: &App) -> Option<String> {
        let command = self.command.read(cx).text(cx);
        let args = self
            .arguments
            .iter()
            .map(|field| field.read(cx).text(cx).to_string())
            .collect::<Vec<_>>();
        let directory = if self.is_maven_run(cx) {
            self.java_module.read(cx).text(cx)
        } else {
            self.cwd.read(cx).text(cx)
        };
        let suggestion = task::TaskTab::suggest(
            &command,
            &args,
            Some(std::path::Path::new(directory.as_str())),
        );
        suggestion.title.or_else(|| {
            if !self.is_java_run(cx) {
                return None;
            }
            let class = self.java_main_class.read(cx).text(cx);
            class
                .trim()
                .rsplit('.')
                .next()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
    }

    fn changes(&self, cx: &App) -> Result<Value> {
        let label = self.label.read(cx).text(cx);
        let command = self.command.read(cx).text(cx);
        if label.trim().is_empty() {
            bail!("{}", translate(cx, "Enter a configuration name."));
        }
        let attach = matches!(&self.configuration, Configuration::Debug(scenario) if scenario.config["request"] == "attach");
        if command.trim().is_empty() && !attach {
            bail!("{}", translate(cx, "Enter a command or entry point."));
        }
        let mut arguments = self
            .arguments
            .iter()
            .map(|field| field.read(cx).text(cx).to_string())
            .collect::<Vec<_>>();
        if self.is_maven_run(cx) {
            let spring = self.spring_profiles.read(cx).text(cx);
            let maven = self.maven_profiles.read(cx).text(cx);
            if !spring.trim().is_empty() {
                arguments.push(format!("-Dspring-boot.run.profiles={}", spring.trim()));
            }
            if !maven.trim().is_empty() {
                arguments.push(format!("-P{}", maven.trim()));
            }
            let program = self.spring_arguments.read(cx).text(cx);
            let vm = self.vm_arguments.read(cx).text(cx);
            if !program.trim().is_empty() {
                arguments.push(format!("-Dspring-boot.run.arguments={}", program.trim()));
            }
            if !vm.trim().is_empty() {
                arguments.push(format!("-Dspring-boot.run.jvmArguments={}", vm.trim()));
            }
        }
        let args = if self.arguments_as_string {
            Value::String(arguments.join(" "))
        } else {
            json!(arguments)
        };
        let env = environment_values(self.environment.iter().map(|(name, value)| {
            (
                name.read(cx).text(cx).to_string(),
                value.read(cx).text(cx).to_string(),
            )
        }))?;
        let preparation = match self.before_launch {
            1 => BeforeLaunch::Disabled,
            2 => {
                let steps = self
                    .steps
                    .iter()
                    .map(|step| {
                        let command = step.command.read(cx).text(cx);
                        anyhow::ensure!(
                            !command.trim().is_empty(),
                            "{}",
                            translate(cx, "Enter a command for each before-launch step.")
                        );
                        let cwd = step.cwd.read(cx).text(cx);
                        Ok(LaunchStep {
                            command: command.trim().into(),
                            args: step
                                .args
                                .iter()
                                .map(|arg| arg.read(cx).text(cx).to_string())
                                .collect(),
                            cwd: (!cwd.trim().is_empty()).then(|| cwd.trim().into()),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                BeforeLaunch::Custom { steps }
            }
            _ => BeforeLaunch::Automatic,
        };
        let cwd = self.cwd.read(cx).text(cx);
        let mut value = self.original.clone().unwrap_or(self.configuration.value()?);
        value["label"] = label.trim().into();
        if !attach {
            value[self.configuration.entry_key()] = command.trim().into();
        }
        value["args"] = json!(args);
        value["env"] = json!(env);
        if self.is_java_run(cx) {
            let module = self.java_module.read(cx).text(cx);
            let main = self.java_main_class.read(cx).text(cx);
            if !self.is_maven_run(cx) && main.trim().is_empty() {
                bail!(
                    "Choose a Java main class. If detection is still running, wait for it to finish."
                );
            }
            value["java"] = serde_json::to_value(task::JavaLaunch {
                module: (!module.trim().is_empty()).then(|| module.trim().to_owned()),
                main_class: (!main.trim().is_empty()).then(|| main.trim().to_owned()),
                source_file: None,
            })?;
        }
        if preparation.is_automatic() {
            value
                .as_object_mut()
                .context("Expected a configuration object")?
                .remove("before_launch");
        } else {
            value["before_launch"] = serde_json::to_value(preparation)?;
        }
        if matches!(&self.configuration, Configuration::Debug(scenario) if scenario.adapter.as_ref() == "Java")
        {
            let vm = self.vm_arguments.read(cx).text(cx);
            // Preserve array-shaped or advanced VM arguments unless the text field was changed.
            if !vm.is_empty() || value["vmArgs"].is_string() {
                value["vmArgs"] = vm.into();
            }
        }
        if matches!(self.configuration, Configuration::Task(_)) {
            let title = self.tab_title.read(cx).text(cx);
            if title.trim().is_empty() {
                value
                    .as_object_mut()
                    .context("Expected a configuration object")?
                    .remove("tab_title");
            } else {
                value["tab_title"] = title.trim().into();
            }
            value["literal_args"] = self.literal_args.into();
            value["allow_concurrent_runs"] = self.parallel.into();
            if self.parallel {
                value["use_new_terminal"] = true.into();
            }
        }
        if cwd.trim().is_empty() {
            value
                .as_object_mut()
                .context("Expected a configuration object")?
                .remove("cwd");
        } else {
            value["cwd"] = cwd.trim().into();
        }
        Ok(value)
    }

    fn persist(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<Result<()>> {
        let value = match self.changes(cx) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return Task::ready(Err(error));
            }
        };
        if self.saving {
            return Task::ready(Err(anyhow::anyhow!(
                "{}",
                translate(cx, "A save is already in progress")
            )));
        }
        let Some(buffer) = self.buffer.clone() else {
            return Task::ready(Err(anyhow::anyhow!(
                "{}",
                translate(cx, "The configuration is still loading")
            )));
        };
        let Some(workspace) = self.workspace.upgrade() else {
            return Task::ready(Err(anyhow::anyhow!(
                "{}",
                translate(cx, "The project was closed")
            )));
        };
        let project = workspace.read(cx).project().clone();
        let original = self.original.clone();
        let content = buffer.read(cx).text();
        let (range, replacement) = match configuration_edit(&content, original.as_ref(), &value) {
            Ok(edit) => edit,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return Task::ready(Err(error));
            }
        };
        // Do not silently save unrelated unsaved changes from a JSON editor.
        if buffer.read(cx).is_dirty() {
            return Task::ready(Err(anyhow::anyhow!(
                "{}",
                translate(
                    cx,
                    "Save or revert changes in the configuration JSON file first."
                )
            )));
        }
        self.saving = true;
        let revision = self.revision;
        buffer.update(cx, |buffer, cx| {
            buffer.edit([(range, replacement)], None, cx);
        });
        let save = project.update(cx, |project, cx| project.save_buffer(buffer.clone(), cx));
        cx.spawn_in(window, async move |this, cx| {
            let result = save.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                match &result {
                    Ok(()) => {
                        // Make Save immediately visible to Recent, including when the file watcher
                        // has not yet delivered its notification.
                        if matches!(this.configuration, Configuration::Task(_))
                            && !buffer.read(cx).is_dirty()
                        {
                            let project = project.read(cx);
                            if let Some(inventory) =
                                project.task_store().read(cx).task_inventory().cloned()
                            {
                                let path = project.find_project_path(&this.path, cx);
                                let location =
                                    TaskSettingsLocation::for_file(&this.path, path.as_ref());
                                let content = buffer.read(cx).text();
                                inventory
                                    .update(cx, |inventory, _| {
                                        inventory.update_file_based_tasks(location, Some(&content))
                                    })
                                    .log_err();
                            }
                        }
                        this.original = Some(value);
                        this.dirty = this.revision != revision;
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.emit(ItemEvent::UpdateTab);
                cx.notify();
            })?;
            result
        })
    }
}

/// Locate only top-level objects; comments, other entries and unknown fields remain untouched.
fn find_configuration(
    content: &str,
    label: &str,
) -> Result<Option<(std::ops::Range<usize>, Value)>> {
    if content.trim().is_empty() {
        return Ok(None);
    }
    let _: Vec<Value> = serde_json_lenient::from_str(content)
        .context("The configuration file must contain a valid JSON array.")?;
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&tree_sitter_json::LANGUAGE.into())?;
    let tree = parser
        .parse(content, None)
        .context("Could not parse configuration file")?;
    let array = tree
        .root_node()
        .named_children(&mut tree.root_node().walk())
        .find(|node| node.kind() == "array")
        .context("Expected a configuration array")?;
    let mut found = None;
    for node in array
        .named_children(&mut array.walk())
        .filter(|node| node.kind() == "object")
    {
        let value: Value = serde_json_lenient::from_str(&content[node.byte_range()])?;
        if value["label"].as_str() == Some(label) {
            if found.is_some() {
                bail!(
                    "More than one configuration has this name. Give them unique names in the JSON file first."
                );
            }
            found = Some((node.byte_range(), value));
        }
    }
    Ok(found)
}

fn configuration_edit(
    content: &str,
    original: Option<&Value>,
    value: &Value,
) -> Result<(std::ops::Range<usize>, String)> {
    let label = value["label"]
        .as_str()
        .context("Missing configuration name")?;
    let duplicate = find_configuration(content, label)?;
    if let Some(original) = original {
        let old_label = original["label"]
            .as_str()
            .context("Missing original name")?;
        if label != old_label && duplicate.is_some() {
            bail!("A configuration with this name already exists.");
        }
        let (range, current) = find_configuration(content, old_label)?
            .context("This configuration was removed. Reopen it from Run.")?;
        if current != *original {
            bail!(
                "This configuration changed outside the form. Reopen it from Run to avoid overwriting changes."
            );
        }
        return Ok((range, serde_json::to_string_pretty(value)?));
    }
    if duplicate.is_some() {
        bail!("A configuration with this name already exists. Choose a new name for the copy.");
    }
    let serialized = serde_json::to_string_pretty(value)?;
    if content.trim().is_empty() {
        return Ok((0..content.len(), format!("[\n{serialized}\n]\n")));
    }
    let values: Vec<Value> = serde_json_lenient::from_str(content)?;
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&tree_sitter_json::LANGUAGE.into())?;
    let tree = parser
        .parse(content, None)
        .context("Could not parse configurations")?;
    let array = tree
        .root_node()
        .named_children(&mut tree.root_node().walk())
        .find(|node| node.kind() == "array")
        .context("Expected an array")?;
    // Insert before any existing trailing comma, so JSONC stays valid.
    let position = array
        .named_children(&mut array.walk())
        .filter(|node| node.kind() == "object")
        .last()
        .map(|node| node.end_byte())
        .unwrap_or(array.start_byte() + 1);
    Ok((
        position..position,
        format!("{}\n{serialized}", if values.is_empty() { "" } else { "," }),
    ))
}

impl EventEmitter<ItemEvent> for RunConfiguration {}
impl Focusable for RunConfiguration {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.label.focus_handle(cx)
    }
}
impl Item for RunConfiguration {
    type Event = ItemEvent;
    fn to_item_events(event: &ItemEvent, callback: &mut dyn FnMut(ItemEvent)) {
        callback(*event);
    }
    fn tab_content_text(&self, _: usize, cx: &App) -> SharedString {
        format!("{}: {}", translate(cx, "Run"), self.label.read(cx).text(cx)).into()
    }
    fn is_dirty(&self, _: &App) -> bool {
        self.dirty
    }
    fn active_project_path(&self, _: &App) -> Option<project::ProjectPath> {
        self.configuration_path.clone()
    }
    fn can_save(&self, _: &App) -> bool {
        self.buffer.is_some() && !self.saving
    }
    fn save(
        &mut self,
        _: SaveOptions,
        _: Entity<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        self.persist(window, cx)
    }
}
fn environment_values(
    rows: impl IntoIterator<Item = (String, String)>,
) -> Result<collections::HashMap<String, String>> {
    let mut result = collections::HashMap::default();
    let mut names = collections::HashSet::default();
    for (name, value) in rows {
        let name = name.trim();
        if name.is_empty() && value.is_empty() {
            continue;
        }
        anyhow::ensure!(
            !name.is_empty() && !name.contains(['=', '\0', '\n', '\r']),
            "Enter a valid environment variable name."
        );
        anyhow::ensure!(
            !value.contains('\0'),
            "Environment variable values cannot contain NUL."
        );
        let key = if cfg!(windows) {
            name.to_ascii_uppercase()
        } else {
            name.to_owned()
        };
        anyhow::ensure!(
            names.insert(key),
            "Environment variable {name} is listed more than once."
        );
        result.insert(name.to_owned(), value);
    }
    Ok(result)
}

fn form_row(label: &'static str, content: impl IntoElement) -> impl IntoElement {
    h_flex()
        .items_start()
        .gap_4()
        .child(
            div()
                .w(px(150.))
                .flex_shrink_0()
                .pt_1()
                .child(Label::new(label)),
        )
        .child(div().flex_1().min_w_0().child(content))
}

impl Render for RunConfiguration {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut arguments = v_flex().gap_2();
        for (index, arg) in self.arguments.iter().enumerate() {
            arguments = arguments.child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(arg.clone()))
                    .child(
                        Button::new(("remove-argument", index), translate(cx, "Remove")).on_click(
                            cx.listener(move |this, _, window, cx| {
                                if index < this.arguments.len() {
                                    this.arguments.remove(index);
                                    this.observe_fields(window, cx);
                                    this.mark_dirty(cx);
                                }
                            }),
                        ),
                    ),
            );
        }
        arguments = arguments.child(
            Button::new("add-argument", translate(cx, "Add Argument")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.arguments
                        .push(field("", "For example: --server.port=8080", window, cx));
                    this.observe_fields(window, cx);
                    this.mark_dirty(cx);
                },
            )),
        );
        let mut environment = v_flex().gap_2();
        for (index, (name, value)) in self.environment.iter().enumerate() {
            environment = environment.child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(name.clone()))
                    .child(div().flex_1().child(value.clone()))
                    .child(
                        Button::new(("remove-environment", index), translate(cx, "Remove"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if index < this.environment.len() {
                                    this.environment.remove(index);
                                    this.observe_fields(window, cx);
                                    this.mark_dirty(cx);
                                }
                            })),
                    ),
            );
        }
        environment = environment.child(
            Button::new("add-environment", translate(cx, "Add Variable")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.environment.push((
                        field("", "For example: JAVA_HOME", window, cx),
                        field("", "Value", window, cx),
                    ));
                    this.observe_fields(window, cx);
                    this.mark_dirty(cx);
                },
            )),
        );
        let mut preparation = v_flex().gap_3().child(
            h_flex().gap_2().children(
                ["Automatic", "Skip Build", "Custom Steps"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, name)| {
                        Button::new(("before-launch-mode", index), translate(cx, name))
                            .toggle_state(self.before_launch == index)
                            .selected_style(ButtonStyle::Tinted(ui::TintColor::Accent))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.before_launch = index;
                                this.mark_dirty(cx);
                            }))
                    }),
            ),
        );
        preparation = preparation.child(Label::new(match self.before_launch {
            1 => translate(cx, "Run using existing outputs. Select this only when another tool builds the project."),
            2 => translate(cx, "Steps run in order and inherit the project's environment. A failed step prevents launch."),
            _ => translate(cx, "Maven multi-module applications build their dependencies before launch. Other commands keep their normal build behavior. Existing debug build tasks are preserved."),
        }).size(LabelSize::Small).color(Color::Muted));
        if self.before_launch == 2 {
            for (index, step) in self.steps.iter().enumerate() {
                let mut card = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().colors().element_background)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(Label::new(format!(
                                "{} {}",
                                translate(cx, "Step"),
                                index + 1
                            )))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new(("step-up", index), translate(cx, "Move Up"))
                                            .disabled(index == 0)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if index > 0 && index < this.steps.len() {
                                                    this.steps.swap(index, index - 1);
                                                    this.mark_dirty(cx);
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new(
                                            ("step-remove", index),
                                            translate(cx, "Remove"),
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                if index < this.steps.len() {
                                                    this.steps.remove(index);
                                                    this.observe_fields(window, cx);
                                                    this.mark_dirty(cx);
                                                }
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(form_row(translate(cx, "Command"), step.command.clone()))
                    .child(form_row(
                        translate(cx, "Working directory"),
                        step.cwd.clone(),
                    ));
                for (argument, value) in step.args.iter().enumerate() {
                    card = card.child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(value.clone()))
                            .child(
                                Button::new(
                                    SharedString::from(format!("step-{index}-arg-{argument}")),
                                    translate(cx, "Remove"),
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if let Some(step) = this.steps.get_mut(index)
                                            && argument < step.args.len()
                                        {
                                            step.args.remove(argument);
                                            this.observe_fields(window, cx);
                                            this.mark_dirty(cx);
                                        }
                                    },
                                )),
                            ),
                    );
                }
                card = card.child(
                    Button::new(("step-add-argument", index), translate(cx, "Add Argument"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(step) = this.steps.get_mut(index) {
                                step.args.push(field(
                                    "",
                                    "Argument (one value per row)",
                                    window,
                                    cx,
                                ));
                                this.observe_fields(window, cx);
                                this.mark_dirty(cx);
                            }
                        })),
                );
                preparation = preparation.child(card);
            }
            preparation = preparation.child(
                Button::new("add-before-launch", translate(cx, "Add Step")).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.steps.push(StepFields {
                            command: field("", "For example: npm", window, cx),
                            cwd: field("", "Use application working directory", window, cx),
                            args: Vec::new(),
                        });
                        this.observe_fields(window, cx);
                        this.mark_dirty(cx);
                    },
                )),
            );
        }
        let workspace = self.workspace.clone();
        let form = cx.weak_entity();
        let java_run = self.is_java_run(cx);
        let worktree_id = self
            .configuration_path
            .as_ref()
            .map(|path| path.worktree_id);
        let modules = PopoverMenu::new("run-module-selector")
            .trigger(
                Button::new("choose-run-module", translate(cx, "Choose Module"))
                    .end_icon(Icon::new(IconName::ChevronDown)),
            )
            .menu(move |window, cx| {
                let workspace = workspace.upgrade()?;
                let project = workspace.read(cx).project().read(cx);
                let modules = project
                    .detected_projects(cx)
                    .into_iter()
                    .filter(|detected| {
                        Some(detected.worktree_id) == worktree_id
                            && (!java_run
                                || detected.kinds.contains(
                                    &project::development_environment::ProjectKind::Maven,
                                ))
                    })
                    .filter_map(|detected| {
                        let tree = project.worktree_for_id(detected.worktree_id, cx)?;
                        Some(tree.read(cx).abs_path().join(detected.path.as_std_path()))
                    })
                    .collect::<Vec<_>>();
                let form = form.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for directory in modules {
                        let form = form.clone();
                        menu = menu.entry(
                            directory.to_string_lossy().into_owned(),
                            None,
                            move |window, cx| {
                                form.update(cx, |form, cx| {
                                    if java_run {
                                        form.java_module.update(cx, |field, cx| {
                                            field.set_text(&directory.to_string_lossy(), window, cx)
                                        });
                                        form.java_main_class
                                            .update(cx, |field, cx| field.set_text("", window, cx));
                                        form.refresh_java_classes(window, cx);
                                    } else {
                                        form.cwd.update(cx, |field, cx| {
                                            field.set_text(&directory.to_string_lossy(), window, cx)
                                        });
                                    }
                                })
                                .log_err();
                            },
                        );
                    }
                    menu
                }))
            });
        let form = cx.weak_entity();
        let main_classes = PopoverMenu::new("run-main-class-selector")
            .trigger(
                Button::new(
                    "choose-run-main",
                    if self.java_loading {
                        translate(cx, "Detecting…")
                    } else {
                        translate(cx, "Choose Main Class")
                    },
                )
                .disabled(self.java_loading || self.java_candidates.is_empty())
                .end_icon(Icon::new(IconName::ChevronDown)),
            )
            .menu(move |window, cx| {
                let candidates = form.upgrade()?.read(cx).java_candidates.clone();
                let form = form.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for (module, class) in candidates {
                        let form = form.clone();
                        menu = menu.entry(
                            format!(
                                "{} · {}{}",
                                class.name,
                                module.file_name().unwrap_or_default().to_string_lossy(),
                                if class.spring_boot {
                                    " · Spring Boot"
                                } else {
                                    ""
                                }
                            ),
                            None,
                            move |window, cx| {
                                form.update(cx, |form, cx| {
                                    form.java_module.update(cx, |field, cx| {
                                        field.set_text(&module.to_string_lossy(), window, cx)
                                    });
                                    form.java_main_class.update(cx, |field, cx| {
                                        field.set_text(&class.name, window, cx)
                                    });
                                })
                                .log_err();
                            },
                        );
                    }
                    menu
                }))
            });
        let is_java = matches!(&self.configuration, Configuration::Debug(scenario) if scenario.adapter.as_ref() == "Java");
        let is_task = matches!(self.configuration, Configuration::Task(_));
        let ready = self.buffer.is_some() && !self.saving && !self.java_loading;
        v_flex().id("run-configuration").size_full().overflow_y_scroll().p_6()
            .child(v_flex().w_full().max_w(px(900.)).gap_4()
                .child(h_flex().justify_between().child(Label::new(translate(cx, "Run Configuration")).size(LabelSize::Large))
                    .child(Button::new("run-json", translate(cx, "Open Source Configuration")).disabled(!ready).tooltip(Tooltip::localized("Saves this form and opens the matching configuration file")).on_click(cx.listener(|this, _, window, cx| this.open_source(window, cx)))))
                .child(form_row(translate(cx, "Name"), self.label.clone()))
                .child(form_row(match self.configuration.entry_key() { "command" => translate(cx, "Command"), "mainClass" => translate(cx, "Main class"), "module" => translate(cx, "Module"), _ => translate(cx, "Program") }, self.command.clone()))
                .child(form_row(if java_run { translate(cx, "Application module") } else { translate(cx, "Project directory") }, v_flex().gap_2().when(java_run, |this| this.child(self.java_module.clone())).child(div().debug_selector(|| "run-module-picker".into()).child(modules))))
                .when(java_run, |this| this
                    .child(form_row(translate(cx, "Main class"), v_flex().gap_2().child(self.java_main_class.clone()).child(h_flex().gap_2().child(main_classes).child(Button::new("refresh-java-mains", translate(cx, "Detect Again")).disabled(self.java_loading).on_click(cx.listener(|this, _, window, cx| this.refresh_java_classes(window, cx)))))))
                    .child(Label::new(translate(cx, "The application module supplies the classpath. A unique Spring Boot entry point is selected automatically; other main classes can be chosen above.")).size(LabelSize::Small).color(Color::Muted)))
                .child(form_row(translate(cx, "Working directory"), h_flex().gap_2().child(self.cwd.clone()).child(Button::new("browse-run-directory", translate(cx, "Browse…")).on_click(cx.listener(|this, _, window, cx| this.browse_directory(window, cx))))))
                .child(form_row(if self.is_maven_run(cx) { translate(cx, "Maven arguments") } else { translate(cx, "Arguments") }, arguments))
                .child(Label::new(if self.arguments_as_string { translate(cx, "This adapter uses a command-line string. Enter program arguments in the row above.") } else if self.literal_args || !is_task { translate(cx, "Each row is one argument. Paths and values containing spaces are quoted automatically.") } else { translate(cx, "This existing task uses shell syntax in its arguments. You can switch to literal values in Advanced Options.") }).size(LabelSize::Small).color(Color::Muted))
                .when(self.is_maven_run(cx), |this| this.child(form_row(translate(cx, "Spring profiles"), self.spring_profiles.clone())).child(form_row(translate(cx, "Maven profiles"), self.maven_profiles.clone())).child(form_row(translate(cx, "Program arguments"), self.spring_arguments.clone())))
                .when(is_java || self.is_maven_run(cx), |this| this.child(form_row(translate(cx, "JVM options"), self.vm_arguments.clone())))
                .child(form_row(translate(cx, "Environment"), environment))
                .child(h_flex().gap_2().child(Label::new(translate(cx, "JDK, Maven and interpreters inherit project settings.")).size(LabelSize::Small).color(Color::Muted))
                    .child(Button::new("run-toolchains", translate(cx, "Project Toolchains…")).on_click(cx.listener(|this, _, window, cx| {
                        let target = this.active_project_path(cx).map(|path| lineloft_actions::OpenSettingsAtTarget::Project { worktree_id: path.worktree_id.to_usize() });
                        window.dispatch_action(lineloft_actions::OpenSettingsPage { page: "Toolchains".into(), target }.boxed_clone(), cx);
                    }))))
                .child(form_row(translate(cx, "Before launch"), preparation))
                .child(div().debug_selector(|| "run-advanced-options".into()).child(Button::new("run-advanced", if self.advanced { translate(cx, "Hide Advanced Options") } else { translate(cx, "Advanced Options") }).on_click(cx.listener(|this, _, _, cx| { this.advanced = !this.advanced; cx.notify(); }))))
                .when(self.advanced && is_task, |this| this.child(v_flex().gap_2()
                    .child(form_row(translate(cx, "Tab title"), h_flex().gap_2().child(div().flex_1().min_w_0().child(self.tab_title.clone()))
                        .when_some(self.suggested_tab_title(cx), |row, title| {
                            row.child(div().debug_selector(|| "run-suggested-title".into()).child(Button::new("use-suggested-tab-title", format!("{} {title}", translate(cx, "Use")))
                                .disabled(self.tab_title.read(cx).text(cx).as_str() == title)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.tab_title.update(cx, |field, cx| field.set_text(&title, window, cx));
                                    this.mark_dirty(cx);
                                }))))
                        })))
                    .child(Switch::new("run-literal-args", ToggleState::from(self.literal_args)).label(translate(cx, "Quote argument values automatically")).label_position(SwitchLabelPosition::End).on_click(cx.listener(|this, state: &ToggleState, _, cx| { this.literal_args = *state == ToggleState::Selected; this.mark_dirty(cx); })))
                    .child(Switch::new("run-parallel", ToggleState::from(self.parallel)).label(translate(cx, "Allow concurrent instances")).label_position(SwitchLabelPosition::End).on_click(cx.listener(|this, state: &ToggleState, _, cx| { this.parallel = *state == ToggleState::Selected; this.mark_dirty(cx); })))))
                .when_some(self.error.clone(), |this, error| this.child(Label::new(error).color(Color::Error)))
                .child(h_flex().gap_2()
                    .child(Button::new("save-run", if self.saving { translate(cx, "Saving…") } else { translate(cx, "Save Configuration") }).disabled(!ready || !self.dirty).on_click(cx.listener(|this, _, window, cx| { this.persist(window, cx).detach_and_prompt_err(translate(cx, "Could not save configuration"), window, cx, |_, _, _| None); })))
                    .child(Button::new("save-and-run", if is_task { translate(cx, "Save and Run") } else { translate(cx, "Save and Debug") }).disabled(!ready).on_click(cx.listener(|this, _, window, cx| this.save_and_run(window, cx)))))
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    async fn java_form_selects_the_application_without_changing_its_working_directory(
        cx: &mut gpui::TestAppContext,
    ) {
        use project::{FakeFs, Fs as _};
        use util::path;
        crate::tests::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/reactor"), json!({
            "pom.xml": "<project><packaging>pom</packaging><modules><module>app</module><module>common</module></modules></project>",
            "app": {"pom.xml":"<project/>","src":{"main":{"java":{"example":{"App.java": "package example; @SpringBootApplication public class App { public static void main(String[] args) {} }", "Utility.java":"package example; class Utility { public static void main(String[] args) {} }"}}}}},
            "common": {"pom.xml":"<project/>"}, ".lineloft":{"tasks.json":"[]"}
        })).await;
        let project = Project::test(fs.clone(), [path!("/reactor").as_ref()], cx).await;
        let window = crate::tests::init_test_workspace(&project, cx).await;
        let cx = &mut gpui::VisualTestContext::from_window(*window, cx);
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        let worktree = project.read_with(cx, |project, cx| {
            project.visible_worktrees(cx).next().unwrap().read(cx).id()
        });
        cx.update(|window, cx| {
            RunConfiguration::open(
                workspace.downgrade(),
                Configuration::Task(TaskTemplate {
                    label: "Boot".into(),
                    command: "mvn".into(),
                    args: vec!["spring-boot:run".into()],
                    cwd: Some(path!("/reactor").into()),
                    ..Default::default()
                }),
                None,
                Some(worktree),
                task::TaskContext::default(),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let form = workspace.read_with(cx, |workspace, cx| {
            workspace
                .items_of_type::<RunConfiguration>(cx)
                .next()
                .unwrap()
        });
        form.read_with(cx, |form, cx| {
            assert_eq!(form.java_main_class.read(cx).text(cx), "example.App");
            assert_eq!(form.java_module.read(cx).text(cx), path!("/reactor/app"));
            assert_eq!(form.cwd.read(cx).text(cx), path!("/reactor"));
            assert_eq!(form.java_candidates.len(), 2);
            assert_eq!(form.suggested_tab_title(cx).as_deref(), Some("app"));
        });
        cx.simulate_resize(gpui::size(px(1150.), px(1200.)));
        let advanced = cx.debug_bounds("run-advanced-options").unwrap();
        cx.simulate_click(
            gpui::point(advanced.left() + px(30.), advanced.center().y),
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
        let suggestion = cx.debug_bounds("run-suggested-title").unwrap();
        cx.simulate_click(suggestion.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            form.read_with(cx, |form, cx| form.tab_title.read(cx).text(cx)),
            "app"
        );
        form.update_in(cx, |form, window, cx| form.persist(window, cx))
            .await
            .unwrap();
        let saved = fs
            .load(std::path::Path::new(path!("/reactor/.lineloft/tasks.json")))
            .await
            .unwrap();
        let tasks: Vec<TaskTemplate> = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            tasks[0].java.as_ref().unwrap().main_class.as_deref(),
            Some("example.App")
        );
        assert_eq!(tasks[0].cwd.as_deref(), Some(path!("/reactor")));
        assert_eq!(tasks[0].label, "Boot");
        assert_eq!(tasks[0].tab_title.as_deref(), Some("app"));
        form.update_in(cx, |form, window, cx| {
            form.tab_title
                .update(cx, |field, cx| field.set_text("", window, cx));
            assert!(form.changes(cx).unwrap().get("tab_title").is_none());
        });
    }

    #[test]
    fn environment_table_preserves_values_and_rejects_ambiguous_names() {
        let env = environment_values([
            ("JAVA_HOME".into(), "C:\\Java SDK\\jdk-21".into()),
            ("TOKEN".into(), "a=b; $literal".into()),
            (String::new(), String::new()),
        ])
        .unwrap();
        assert_eq!(env["JAVA_HOME"], "C:\\Java SDK\\jdk-21");
        assert_eq!(env["TOKEN"], "a=b; $literal");
        assert!(environment_values([("X".into(), "1".into()), ("X".into(), "2".into())]).is_err());
        assert!(environment_values([("".into(), "value".into())]).is_err());
    }
    #[test]
    fn edits_preserve_other_entries_and_detect_conflicts() {
        let content = "[\n// keep this comment\n{\"label\":\"server\",\"command\":\"mvn\",\"custom\":true},\n{\"label\":\"web\",\"command\":\"pnpm\"},\n]";
        let original = find_configuration(content, "server").unwrap().unwrap().1;
        let mut changed = original.clone();
        changed["args"] = json!(["spring-boot:run"]);
        let (range, replacement) = configuration_edit(content, Some(&original), &changed).unwrap();
        let mut result = content.to_owned();
        result.replace_range(range, &replacement);
        assert!(result.contains("// keep this comment"));
        assert!(result.contains("{\"label\":\"web\",\"command\":\"pnpm\"}"));
        assert_eq!(
            find_configuration(&result, "server").unwrap().unwrap().1["custom"],
            true
        );
        assert!(configuration_edit(&result, Some(&original), &changed).is_err());
    }
    #[test]
    fn appends_to_jsonc_and_rejects_duplicate_names() {
        let value = json!({"label":"api", "command":"go"});
        for content in [
            "",
            "[// comment\n]",
            "[{\"label\":\"web\",\"command\":\"pnpm\"}, // trailing\n]",
        ] {
            let (range, replacement) = configuration_edit(content, None, &value).unwrap();
            let mut result = content.to_owned();
            result.replace_range(range, &replacement);
            assert!(find_configuration(&result, "api").unwrap().is_some());
            assert!(configuration_edit(&result, None, &value).is_err());
        }
    }

    #[gpui::test]
    async fn configuration_form_saves_to_its_workspace(cx: &mut gpui::TestAppContext) {
        use project::{FakeFs, Fs as _};
        use util::path;
        crate::tests::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/project"),
            json!({"main.py": "print('hello')", "module": {"pom.xml": "<project/>"}, ".lineloft": {"tasks.json": "[]"}}),
        )
        .await;
        let project = Project::test(fs.clone(), [path!("/project").as_ref()], cx).await;
        let window = crate::tests::init_test_workspace(&project, cx).await;
        let cx = &mut gpui::VisualTestContext::from_window(*window, cx);
        let workspace = window
            .read_with(cx, |multi, _| multi.workspace().clone())
            .unwrap();
        let worktree = project.read_with(cx, |project, cx| {
            project.visible_worktrees(cx).next().unwrap().read(cx).id()
        });
        cx.update(|window, cx| {
            RunConfiguration::open(
                workspace.downgrade(),
                Configuration::Task(TaskTemplate {
                    label: "Python application".into(),
                    command: "python".into(),
                    args: vec!["main.py".into()],
                    ..Default::default()
                }),
                None,
                Some(worktree),
                task::TaskContext::default(),
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let form = workspace.read_with(cx, |workspace, cx| {
            workspace
                .items_of_type::<RunConfiguration>(cx)
                .next()
                .unwrap()
        });
        assert!(form.read_with(cx, |form, _| form.buffer.is_some()));
        let selector = cx.debug_bounds("run-module-picker").unwrap();
        cx.simulate_click(selector.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let module = cx
            .debug_bounds(concat!("MENU_ITEM-", path!("/project/module")))
            .expect("The module selector should list detected projects");
        cx.simulate_click(module.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            form.read_with(cx, |form, cx| form.cwd.read(cx).text(cx)),
            path!("/project/module")
        );
        form.update_in(cx, |form, window, cx| form.persist(window, cx))
            .await
            .unwrap();
        let saved = fs
            .load(std::path::Path::new(path!("/project/.lineloft/tasks.json")))
            .await
            .unwrap();
        let value: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(value[0]["command"], "python");
        assert_eq!(value[0]["args"], json!(["main.py"]));
        assert!(!form.read_with(cx, |form, cx| form.is_dirty(cx)));
        form.update_in(cx, |form, window, cx| {
            form.arguments
                .push(field("a b;$literal", "Argument", window, cx));
            form.environment.push((
                field("PYTHONUTF8", "Name", window, cx),
                field("1", "Value", window, cx),
            ));
            form.before_launch = 2;
            form.steps.push(StepFields {
                command: field("python", "Command", window, cx),
                args: vec![field("prepare.py", "Argument", window, cx)],
                cwd: field("tools", "Working directory", window, cx),
            });
            form.observe_fields(window, cx);
            form.mark_dirty(cx);
        });
        form.update_in(cx, |form, window, cx| form.persist(window, cx))
            .await
            .unwrap();
        let saved = fs
            .load(std::path::Path::new(path!("/project/.lineloft/tasks.json")))
            .await
            .unwrap();
        let tasks: Vec<TaskTemplate> = serde_json::from_str(&saved).unwrap();
        assert_eq!(tasks[0].args, ["main.py", "a b;$literal"]);
        assert!(tasks[0].literal_args);
        assert_eq!(tasks[0].env["PYTHONUTF8"], "1");
        assert_eq!(
            tasks[0].before_launch,
            BeforeLaunch::Custom {
                steps: vec![LaunchStep {
                    command: "python".into(),
                    args: vec!["prepare.py".into()],
                    cwd: Some("tools".into())
                }]
            }
        );
    }
}
