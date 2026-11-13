//! A central editor tab for run configurations. Running instances retain their launch snapshot.
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use gpui::{Entity, EventEmitter, Focusable, Subscription, Task, WeakEntity};
use language::Buffer;
use project::{Project, TaskSourceKind, WorktreeId};
use serde_json::{Value, json};
use task::{DebugScenario, TaskTemplate};
use ui::{Switch, SwitchLabelPosition, ToggleState, Tooltip, prelude::*};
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
    buffer: Option<Entity<Buffer>>,
    path: PathBuf,
    original: Option<Value>,
    label: Entity<InputField>,
    command: Entity<InputField>,
    arguments: Entity<InputField>,
    cwd: Entity<InputField>,
    environment: Entity<InputField>,
    advanced: bool,
    parallel: bool,
    revision: u64,
    dirty: bool,
    saving: bool,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl RunConfiguration {
    pub(super) fn open(
        workspace: WeakEntity<Workspace>,
        configuration: Configuration,
        source: Option<TaskSourceKind>,
        worktree: Option<WorktreeId>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let result = workspace.update(cx, |workspace, cx| {
            let project = workspace.project().clone();
            let saved_source = source.as_ref().filter(|kind| super::run_menu::is_saved(kind));
            let root = worktree.or_else(|| project.read(cx).visible_worktrees(cx).next().map(|tree| tree.read(cx).id()));
            let path = match saved_source {
                Some(TaskSourceKind::AbsPath { abs_path, .. }) => abs_path.clone(),
                Some(TaskSourceKind::Worktree { id, directory_in_worktree, .. }) if directory_in_worktree.as_unix_str().ends_with(".novcode") => {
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
            let new = saved_source.is_none() || source.as_ref().is_some_and(|kind| matches!(kind, TaskSourceKind::Worktree { directory_in_worktree, .. } if directory_in_worktree.as_unix_str().ends_with(".vscode")));
            let view = cx.new(|cx| {
                let field = |label: &str, value: &str, window: &mut Window, cx: &mut App| {
                    cx.new(|cx| { let field = InputField::new(window, cx, label); field.set_text(value, window, cx); field })
                };
                let label = field("Configuration name", if configuration.label().is_empty() { "New Configuration" } else { configuration.label() }, window, cx);
                let command = field("Command / entry point", value[configuration.entry_key()].as_str().unwrap_or_default(), window, cx);
                let arguments = field("Arguments", &value.get("args").unwrap_or(&json!([])).to_string(), window, cx);
                let cwd = field("Inherit project directory", value["cwd"].as_str().unwrap_or_default(), window, cx);
                let environment = field("Environment variables", &value.get("env").unwrap_or(&json!({})).to_string(), window, cx);
                let mut subscriptions = Vec::new();
                for input in [&label, &command, &arguments, &cwd, &environment] {
                    let this = cx.weak_entity();
                    subscriptions.push(input.read(cx).editor().clone().subscribe(Box::new(move |event, _, cx| {
                        if event == ErasedEditorEvent::BufferEdited { this.update(cx, |this: &mut Self, cx| { if this.buffer.is_some() { this.dirty = true; this.revision += 1; this.error = None; cx.emit(ItemEvent::Edit); cx.notify(); } }).ok(); }
                    }), window, cx));
                }
                Self { parallel: value["allow_concurrent_runs"].as_bool().unwrap_or(false), revision: 0, configuration, workspace: workspace.weak_handle(), buffer: None, path: path.clone(), original: None, label, command, arguments, cwd, environment, advanced: false, dirty: new, saving: false, error: None, _subscriptions: subscriptions }
            });
            workspace.add_item_to_active_pane(Box::new(view.clone()), None, true, window, cx);
            view.update(cx, |view, cx| view.load(new, project, window, cx));
            Ok(())
        });
        Task::ready(result.and_then(|result: Result<()>| result)).detach_and_prompt_err(
            "Could not open run configuration",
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
            "Could not load run configuration",
            window,
            cx,
            |_, _, _| None,
        );
    }

    fn changes(&self, cx: &App) -> Result<Value> {
        let label = self.label.read(cx).text(cx);
        let command = self.command.read(cx).text(cx);
        if label.trim().is_empty() {
            bail!("Enter a configuration name.");
        }
        let attach = matches!(&self.configuration, Configuration::Debug(scenario) if scenario.config["request"] == "attach");
        if command.trim().is_empty() && !attach {
            bail!("Enter a command or entry point.");
        }
        let args: Value = serde_json::from_str(&self.arguments.read(cx).text(cx))
            .context("Arguments must be JSON, for example [\"--port\", \"8080\"].")?;
        if !(args
            .as_array()
            .is_some_and(|args| args.iter().all(Value::is_string))
            || matches!(self.configuration, Configuration::Debug(_)) && args.is_string())
        {
            bail!(
                "Arguments must be an array of strings (or a string for adapters that support it)."
            );
        }
        let env: collections::HashMap<String, String> =
            serde_json::from_str(&self.environment.read(cx).text(cx))
                .context("Environment must be a JSON object of string values.")?;
        let cwd = self.cwd.read(cx).text(cx);
        let mut value = self.original.clone().unwrap_or(self.configuration.value()?);
        value["label"] = label.trim().into();
        if !attach {
            value[self.configuration.entry_key()] = command.trim().into();
        }
        value["args"] = json!(args);
        value["env"] = json!(env);
        if matches!(self.configuration, Configuration::Task(_)) {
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
            return Task::ready(Err(anyhow::anyhow!("A save is already in progress")));
        }
        let Some(buffer) = self.buffer.clone() else {
            return Task::ready(Err(anyhow::anyhow!("The configuration is still loading")));
        };
        let Some(workspace) = self.workspace.upgrade() else {
            return Task::ready(Err(anyhow::anyhow!("The project was closed")));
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
                "Save or revert changes in the configuration JSON file first."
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
        format!("Run: {}", self.label.read(cx).text(cx)).into()
    }
    fn is_dirty(&self, _: &App) -> bool {
        self.dirty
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
impl Render for RunConfiguration {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |label: &'static str, field: Entity<InputField>| {
            h_flex()
                .items_start()
                .gap_4()
                .child(div().w(px(150.)).pt_1().child(Label::new(label)))
                .child(div().flex_1().child(field))
        };
        v_flex().id("run-configuration").size_full().overflow_y_scroll().p_8().child(v_flex().w_full().max_w(px(780.)).gap_4()
            .child(Label::new("Run Configuration").size(LabelSize::Large))
            .child(Label::new(self.path.to_string_lossy().into_owned()).size(LabelSize::Small).color(Color::Muted))
            .child(row("Name", self.label.clone()))
            .child(row(match self.configuration.entry_key() { "command" => "Command", "mainClass" => "Main class", "module" => "Module", _ => "Program" }, self.command.clone()))
            .child(row("Working directory", self.cwd.clone()))
            .child(row("Arguments (JSON)", self.arguments.clone()))
            .child(Label::new("Uses the project's toolchains and environment. Changes apply to the next launch.").color(Color::Muted))
            .child(Button::new("run-advanced", if self.advanced { "Hide Advanced Options" } else { "Advanced Options" }).on_click(cx.listener(|this, _, _, cx| { this.advanced = !this.advanced; cx.notify(); })))
            .when(self.advanced, |this| this.child(row("Environment (JSON)", self.environment.clone()))
                .when(matches!(self.configuration, Configuration::Task(_)), |this| this.child(
                    Switch::new("run-parallel", ToggleState::from(self.parallel)).label("Allow concurrent instances").label_position(SwitchLabelPosition::End).on_click(cx.listener(|this, state: &ToggleState, _, cx| {
                        this.parallel = *state == ToggleState::Selected; this.dirty = true; this.revision += 1; cx.emit(ItemEvent::Edit); cx.notify();
                    })))))
            .when_some(self.error.clone(), |this, error| this.child(Label::new(error).color(Color::Error)))
            .child(h_flex().gap_2().child(Button::new("save-run", if self.saving { "Saving…" } else { "Save Configuration" }).disabled(self.buffer.is_none() || self.saving || !self.dirty).on_click(cx.listener(|this, _, window, cx| { this.persist(window, cx).detach_and_prompt_err("Could not save configuration", window, cx, |_, _, _| None); })))
                .child(Button::new("run-json", "Edit JSON…").tooltip(Tooltip::text("Additional adapter and task options")).on_click(cx.listener(|this, _, window, cx| {
                    let path = this.path.clone();
                    this.workspace.update(cx, |workspace, cx| workspace.open_abs_path(path, workspace::OpenOptions::default(), window, cx).detach_and_log_err(cx)).log_err();
                })))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            json!({"main.py": "print('hello')", ".novcode": {"tasks.json": "[]"}}),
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
        form.update_in(cx, |form, window, cx| form.persist(window, cx))
            .await
            .unwrap();
        let saved = fs
            .load(std::path::Path::new(path!("/project/.novcode/tasks.json")))
            .await
            .unwrap();
        let value: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(value[0]["command"], "python");
        assert_eq!(value[0]["args"], json!(["main.py"]));
        assert!(!form.read_with(cx, |form, cx| form.is_dirty(cx)));
    }
}
