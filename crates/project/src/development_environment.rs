use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, bail};
use collections::HashMap;
use gpui::{App, ReadGlobal};
use settings::{ProjectEnvironmentSettings, Settings as _, SettingsLocation};
use task::SpawnInTerminal;
use util::rel_path::RelPath;
use worktree::{Snapshot, WorktreeId};

use crate::{Project, project_settings::ProjectSettings};

pub fn runtime_override(
    worktree_id: WorktreeId,
    path: &RelPath,
    language: &str,
    cx: &App,
) -> Option<String> {
    let store = settings::SettingsStore::global(cx);
    store
        .get_all_files()
        .into_iter()
        .filter_map(|file| {
            let priority = match &file {
                settings::SettingsFile::Project((id, directory))
                    if *id == worktree_id && path.starts_with(directory) =>
                {
                    directory.as_unix_str().len() + 1
                }
                settings::SettingsFile::User => 0,
                _ => return None,
            };
            let environment = store
                .get_content_for_file(file)?
                .project
                .project_environment
                .as_ref()?;
            let value = match language {
                "Java" => &environment.java_home,
                "JavaScript" | "TypeScript" | "TSX" | "Vue.js" | "Vue" => &environment.node_path,
                "Python" => &environment.python_path,
                "Go" => &environment.go_path,
                _ => return None,
            }
            .as_ref()?;
            Some((priority, value.clone()))
        })
        .max_by_key(|(priority, _)| *priority)
        .map(|(_, value)| value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProjectKind {
    Maven,
    Gradle,
    Node,
    Python,
    Go,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Maven => "Java / Maven",
            Self::Gradle => "Java / Gradle",
            Self::Node => "JavaScript / TypeScript / Vue",
            Self::Python => "Python",
            Self::Go => "Go",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DetectedProject {
    pub worktree_id: WorktreeId,
    pub path: Arc<RelPath>,
    pub kinds: Vec<ProjectKind>,
}

pub fn detected_projects(snapshot: &Snapshot) -> Vec<DetectedProject> {
    let mut roots = BTreeMap::<Arc<RelPath>, Vec<ProjectKind>>::new();
    for entry in snapshot.files(false, 0) {
        let path = entry.path.as_unix_str();
        if path.split('/').any(|part| {
            matches!(
                part,
                "node_modules" | ".git" | ".venv" | "venv" | "__pycache__" | "target" | ".cache"
            )
        }) {
            continue;
        }
        let kind = match entry.path.file_name() {
            Some("pom.xml") => ProjectKind::Maven,
            Some(
                "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts",
            ) => ProjectKind::Gradle,
            Some("package.json") => ProjectKind::Node,
            Some(
                "pyproject.toml" | "setup.py" | "requirements.txt" | "environment.yml"
                | "environment.yaml",
            ) => ProjectKind::Python,
            Some("go.mod" | "go.work") => ProjectKind::Go,
            _ => continue,
        };
        let parent = entry
            .path
            .parent()
            .map(Arc::from)
            .unwrap_or_else(RelPath::empty_arc);
        let kinds = roots.entry(parent).or_default();
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    roots
        .into_iter()
        .map(|(path, kinds)| DetectedProject {
            worktree_id: snapshot.id(),
            path,
            kinds,
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct ResolvedProjectEnvironment {
    pub settings: ProjectEnvironmentSettings,
    pub root: PathBuf,
}

impl ResolvedProjectEnvironment {
    pub fn new(settings: ProjectEnvironmentSettings, root: &Path) -> Self {
        Self {
            settings,
            root: root.to_path_buf(),
        }
    }

    pub fn configured_path(&self, value: &Option<String>) -> Option<PathBuf> {
        let value = value.as_deref()?.trim();
        if value.is_empty() {
            return None;
        }
        Some(util::paths::normalize_path(&self.root.join(value)))
    }

    pub fn java_home(&self) -> Option<PathBuf> {
        self.configured_path(&self.settings.java_home)
    }

    pub fn executable(&self, value: &Option<String>, name: &str) -> Option<PathBuf> {
        let path = self.configured_path(value)?;
        let file_name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if (file_name.eq_ignore_ascii_case(name)
            && (matches!(name, "python" | "node")
                || path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|parent| parent == "bin" || parent == "shims")))
            || file_name.eq_ignore_ascii_case(&format!("{name}.exe"))
            || file_name.eq_ignore_ascii_case(&format!("{name}.cmd"))
            || file_name.eq_ignore_ascii_case(&format!("{name}.bat"))
            || (name == "python" && (file_name.starts_with("python3") || file_name == "python.exe"))
        {
            return Some(path);
        }
        let executable = if cfg!(windows) {
            format!(
                "{name}.{}",
                match name {
                    "mvn" => "cmd",
                    "gradle" => "bat",
                    _ => "exe",
                }
            )
        } else {
            name.to_owned()
        };
        Some(path.join("bin").join(executable))
    }

    pub fn apply_environment(&self, environment: &mut HashMap<String, String>) {
        let mut directories = Vec::new();
        if let Some(home) = self.java_home() {
            set_environment(
                environment,
                "JAVA_HOME",
                home.to_string_lossy().into_owned(),
            );
            directories.push(home.join("bin"));
        }
        for (value, name) in [
            (&self.settings.maven_path, "mvn"),
            (&self.settings.gradle_path, "gradle"),
            (&self.settings.node_path, "node"),
            (&self.settings.python_path, "python"),
            (&self.settings.go_path, "go"),
        ] {
            if let Some(path) = self.executable(value, name)
                && let Some(parent) = path.parent()
            {
                directories.push(parent.to_path_buf());
                if name == "go" {
                    // A previously selected SDK must not leave a mismatched GOROOT behind.
                    set_environment(environment, "GOROOT", String::new());
                }
                if name == "python" {
                    set_environment(environment, "PYTHONHOME", String::new());
                    if cfg!(windows) {
                        // Conda puts native dependencies beside its interpreter, outside Scripts.
                        directories.push(parent.join("Library/bin"));
                        directories.push(parent.join("Scripts"));
                    }
                }
            }
        }
        if !directories.is_empty() {
            let inherited = environment
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
                .map(|(_, value)| value.clone())
                .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
            directories.extend(std::env::split_paths(&inherited));
            let mut unique = Vec::new();
            for directory in directories {
                if !unique.contains(&directory) {
                    unique.push(directory);
                }
            }
            match std::env::join_paths(unique) {
                Ok(path) => {
                    set_environment(environment, "PATH", path.to_string_lossy().into_owned())
                }
                Err(error) => log::error!("Cannot construct project tool PATH: {error}"),
            }
        }
    }

    pub fn apply_run(
        &self,
        task: &mut SpawnInTerminal,
        explicit_env: &HashMap<String, String>,
    ) -> Result<()> {
        let overrides = explicit_env
            .iter()
            .map(|(key, fallback)| {
                let value = task
                    .env
                    .iter()
                    .find(|(name, _)| environment_key_eq(name, key))
                    .map(|(_, value)| value.clone())
                    .unwrap_or_else(|| fallback.clone());
                (key.clone(), value)
            })
            .collect::<HashMap<_, _>>();
        self.apply_environment(&mut task.env);
        for (key, value) in &overrides {
            set_environment(&mut task.env, key, value.clone());
        }
        let Some(command) = task.command.as_deref() else {
            return Ok(());
        };
        let command_name = command
            .replace('\\', "/")
            .rsplit('/')
            .next()
            .unwrap_or(command)
            .to_ascii_lowercase();
        let bare = !command.contains(['/', '\\', ' ', '\t']);
        let replacement = match command_name.as_str() {
            "mvn" | "mvn.cmd" | "mvn.bat" if bare => {
                self.executable(&self.settings.maven_path, "mvn")
            }
            "gradle" | "gradle.bat" | "gradle.cmd" if bare => {
                self.executable(&self.settings.gradle_path, "gradle")
            }
            "node" | "node.exe" if bare => self.executable(&self.settings.node_path, "node"),
            "python" | "python3" | "python.exe" if bare => {
                self.executable(&self.settings.python_path, "python")
            }
            "go" | "go.exe" if bare => self.executable(&self.settings.go_path, "go"),
            "java" | "java.exe" if bare => overrides
                .iter()
                .find(|(key, _)| environment_key_eq(key, "JAVA_HOME"))
                .map(|(_, value)| PathBuf::from(value))
                .or_else(|| self.java_home())
                .map(|home| {
                    home.join("bin")
                        .join(if cfg!(windows) { "java.exe" } else { "java" })
                }),
            _ => None,
        };
        if let Some(replacement) = replacement {
            task.command = Some(if task.literal_args {
                replacement.to_string_lossy().into_owned()
            } else {
                quote_path_for_task(&replacement, &task.shell, true)?
            });
        }
        if matches!(
            command_name.as_str(),
            "mvn" | "mvn.cmd" | "mvn.bat" | "mvnw" | "mvnw.cmd"
        ) && !task.args.iter().any(|arg| {
            arg == "-s"
                || arg == "--settings"
                || arg.starts_with("--settings=")
                || (arg.starts_with("-s") && arg.len() > 2)
        }) && let Some(settings) = self.configured_path(&self.settings.maven_settings)
        {
            task.args.splice(
                0..0,
                [
                    "--settings".into(),
                    if task.literal_args {
                        settings.to_string_lossy().into_owned()
                    } else {
                        quote_path_for_task(&settings, &task.shell, false)?
                    },
                ],
            );
        }
        Ok(())
    }

    pub fn apply_debug(&self, adapter: &str, config: &mut serde_json::Value) {
        let Some(object) = config.as_object_mut() else {
            return;
        };
        if object.get("request").and_then(|value| value.as_str()) == Some("attach") {
            return;
        }
        let executable = match adapter {
            "Java" => object
                .get("env")
                .and_then(|env| env.as_object())
                .and_then(|env| {
                    env.iter()
                        .find(|(key, _)| environment_key_eq(key, "JAVA_HOME"))
                })
                .and_then(|(_, value)| value.as_str())
                .map(PathBuf::from)
                .or_else(|| self.java_home())
                .map(|home| {
                    (
                        "javaExec",
                        home.join("bin")
                            .join(if cfg!(windows) { "java.exe" } else { "java" }),
                    )
                }),
            "Python" => self
                .executable(&self.settings.python_path, "python")
                .map(|path| ("python", path)),
            "JavaScript"
                if object
                    .get("type")
                    .and_then(|value| value.as_str())
                    .is_none_or(|kind| matches!(kind, "node" | "pwa-node"))
                    && !object
                        .get("program")
                        .and_then(|value| value.as_str())
                        .is_some_and(|program| {
                            matches!(program, "npm" | "pnpm" | "yarn" | "bun")
                        }) =>
            {
                self.executable(&self.settings.node_path, "node")
                    .map(|path| ("runtimeExecutable", path))
            }
            _ => None,
        };
        if let Some((key, executable)) = executable {
            object
                .entry(key)
                .or_insert_with(|| executable.to_string_lossy().into_owned().into());
        }
        let mut environment = HashMap::default();
        self.apply_environment(&mut environment);
        if !environment.is_empty() {
            let configured = object.entry("env").or_insert_with(|| serde_json::json!({}));
            if let Some(configured) = configured.as_object_mut() {
                for (key, value) in environment {
                    if !configured
                        .keys()
                        .any(|existing| environment_key_eq(existing, &key))
                    {
                        configured.insert(key, value.into());
                    }
                }
            }
        }
    }

    pub async fn apply_lsp(
        &self,
        server: &str,
        config: &mut serde_json::Value,
        fs: &Arc<dyn fs::Fs>,
    ) -> Result<()> {
        if server == "vtsls"
            && let Some(path) = self.configured_path(&self.settings.typescript_sdk)
        {
            if !fs.is_file(&path.join("tsserver.js")).await {
                bail!(
                    "TypeScript SDK does not contain tsserver.js: {}",
                    path.display()
                );
            }
            for language in ["typescript", "javascript"] {
                *object_child(object_child(config, language), "tsdk") = serde_json::json!(path);
            }
            *object_child(object_child(config, "vtsls"), "autoUseWorkspaceTsdk") = true.into();
        }
        if server == "jdtls" {
            if let Some(home) = self.java_home() {
                let release = fs
                    .load(&home.join("release"))
                    .await
                    .with_context(|| format!("Cannot read project JDK {}", home.display()))?;
                let version = release
                    .lines()
                    .find_map(|line| line.strip_prefix("JAVA_VERSION="))
                    .map(|value| value.trim_matches('"'))
                    .context("Project JDK has no JAVA_VERSION")?;
                let major = version
                    .strip_prefix("1.")
                    .unwrap_or(version)
                    .split(['.', '-', '+'])
                    .next()
                    .and_then(|value| value.parse::<u32>().ok())
                    .context("Invalid project JDK version")?;
                let name = if major <= 8 {
                    format!("JavaSE-1.{major}")
                } else {
                    format!("JavaSE-{major}")
                };
                let java = object_child(config, "java");
                let configuration = object_child(java, "configuration");
                let runtimes = object_child(configuration, "runtimes");
                if !runtimes.is_array() {
                    *runtimes = serde_json::json!([]);
                }
                if let Some(runtimes) = runtimes.as_array_mut() {
                    for runtime in runtimes.iter_mut() {
                        if let Some(runtime) = runtime.as_object_mut() {
                            runtime.insert("default".into(), false.into());
                        }
                    }
                    runtimes.retain(|runtime| {
                        runtime.get("name").and_then(|value| value.as_str()) != Some(&name)
                    });
                    runtimes.push(serde_json::json!({"name":name,"path":home,"default":true}));
                }
            }
            if let Some(path) = self.configured_path(&self.settings.maven_settings) {
                if !fs.is_file(&path).await {
                    bail!(
                        "Maven user settings file does not exist: {}",
                        path.display()
                    );
                }
                let maven = object_child(
                    object_child(object_child(config, "java"), "configuration"),
                    "maven",
                );
                object_child(maven, "userSettings").clone_from(&serde_json::json!(path));
            }
        }
        if matches!(server, "basedpyright" | "pyright")
            && let Some(path) = self.executable(&self.settings.python_path, "python")
        {
            *object_child(object_child(config, "python"), "pythonPath") = serde_json::json!(path);
        }
        Ok(())
    }

    pub async fn validate(&self, fs: &Arc<dyn fs::Fs>) -> Vec<String> {
        let mut issues = Vec::new();
        let mut files = Vec::new();
        if let Some(home) = self.java_home() {
            files.push((
                "Project JDK",
                home.join("bin")
                    .join(if cfg!(windows) { "javac.exe" } else { "javac" }),
            ));
        }
        for (label, value, name) in [
            ("Maven", &self.settings.maven_path, "mvn"),
            ("Gradle", &self.settings.gradle_path, "gradle"),
            ("Node", &self.settings.node_path, "node"),
            ("Python", &self.settings.python_path, "python"),
            ("Go", &self.settings.go_path, "go"),
        ] {
            if let Some(path) = self.executable(value, name) {
                files.push((label, path));
            }
        }
        if let Some(path) = self.configured_path(&self.settings.maven_settings) {
            files.push(("Maven settings", path));
        }
        if let Some(path) = self.configured_path(&self.settings.typescript_sdk) {
            files.push(("TypeScript SDK", path.join("tsserver.js")));
        }
        for (label, path) in files {
            if !fs.is_file(&path).await {
                issues.push(format!("{label}: file not found — {}", path.display()));
            }
        }
        issues
    }

    pub async fn inspection_report(&self, fs: &Arc<dyn fs::Fs>) -> Vec<String> {
        let mut report = self.validate(fs).await;
        if report.is_empty() {
            report.push("Configured paths are valid.".into());
        }
        let mut environment = std::env::vars().collect::<HashMap<_, _>>();
        self.apply_environment(&mut environment);
        let search_path = environment
            .iter()
            .find(|(name, _)| environment_key_eq(name, "PATH"))
            .map(|(_, value)| value);
        let root = if self.root.is_absolute() {
            self.root.clone()
        } else {
            std::env::current_dir().unwrap_or_default()
        };
        for (name, configured) in [
            (
                "java",
                self.java_home().map(|home| {
                    home.join("bin")
                        .join(if cfg!(windows) { "java.exe" } else { "java" })
                }),
            ),
            ("mvn", self.executable(&self.settings.maven_path, "mvn")),
            (
                "gradle",
                self.executable(&self.settings.gradle_path, "gradle"),
            ),
            ("node", self.executable(&self.settings.node_path, "node")),
            (
                "python",
                self.executable(&self.settings.python_path, "python"),
            ),
            ("go", self.executable(&self.settings.go_path, "go")),
        ] {
            let explicit = configured.is_some();
            let path = configured.or_else(|| which::which_in(name, search_path, &root).ok());
            report.push(match path {
                Some(path)=>format!("{name}: {} ({})",path.display(),if explicit{"configured"}else{"editor PATH"}),
                None=>format!("{name}: not found on the editor PATH; choose an installed tool or use the project's wrapper/environment."),
            });
        }
        report.push("Inspection does not run commands or download tools. Wrappers, virtual environments and shell initialization are resolved when running the project.".into());
        report
    }
}

pub(crate) fn quote_path_for_task(
    path: &Path,
    shell: &task::Shell,
    command: bool,
) -> Result<String> {
    use util::shell::{Shell, ShellKind};
    let program = match shell {
        Shell::System => util::get_system_shell(),
        Shell::Program(program) | Shell::WithArguments { program, .. } => program.clone(),
    };
    let kind = ShellKind::new(&program, cfg!(windows));
    let path = path.to_string_lossy();
    if command {
        kind.try_quote_prefix_aware(&path)
    } else {
        kind.try_quote(&path)
    }
    .map(|quoted| quoted.into_owned())
    .context("This shell cannot quote the configured tool path")
}

fn object_child<'a>(value: &'a mut serde_json::Value, key: &str) -> &'a mut serde_json::Value {
    if !value.is_object() {
        *value = serde_json::json!({});
    }
    &mut value[key]
}

fn environment_key_eq(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

fn set_environment(environment: &mut HashMap<String, String>, key: &str, value: String) {
    environment.retain(|existing, _| !environment_key_eq(existing, key));
    environment.insert(key.to_owned(), value);
}

impl Project {
    pub fn detected_projects(&self, cx: &App) -> Vec<DetectedProject> {
        self.visible_worktrees(cx)
            .flat_map(|worktree| detected_projects(&worktree.read(cx).snapshot()))
            .collect()
    }

    pub fn resolved_project_environment(
        &self,
        directory: &Path,
        cx: &App,
    ) -> Option<ResolvedProjectEnvironment> {
        let (worktree, path) = self.find_worktree(directory, cx)?;
        let worktree = worktree.read(cx);
        let settings = ProjectSettings::get(
            Some(SettingsLocation {
                worktree_id: worktree.id(),
                path: &path,
            }),
            cx,
        )
        .project_environment
        .clone();
        Some(ResolvedProjectEnvironment::new(
            settings,
            &worktree.abs_path(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn debug_environment_preserves_launch_overrides_and_attach() {
        let environment = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                java_home: Some("jdk-21".into()),
                node_path: Some("node/node.exe".into()),
                ..Default::default()
            },
            &std::env::temp_dir(),
        );
        let mut config =
            json!({"request":"launch","javaExec":"custom-java","env":{"JAVA_HOME":"custom-home"}});
        environment.apply_debug("Java", &mut config);
        assert_eq!(config["javaExec"], "custom-java");
        assert_eq!(config["env"]["JAVA_HOME"], "custom-home");
        let mut config = json!({"request":"attach","port":5005});
        let original = config.clone();
        environment.apply_debug("Java", &mut config);
        assert_eq!(config, original);
        let mut config = json!({"request":"launch","program":"pnpm"});
        environment.apply_debug("JavaScript", &mut config);
        assert!(config.get("runtimeExecutable").is_none());
    }

    #[test]
    fn selected_interpreters_replace_inherited_sdk_environment() {
        let root = std::env::temp_dir();
        let environment = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                go_path: Some("go".into()),
                python_path: Some("conda/python.exe".into()),
                ..Default::default()
            },
            &root,
        );
        assert_eq!(
            environment.executable(&environment.settings.go_path, "go"),
            Some(
                root.join("go/bin")
                    .join(if cfg!(windows) { "go.exe" } else { "go" })
            )
        );
        let mut variables = HashMap::from_iter([
            ("GOROOT".into(), "old-sdk".into()),
            ("PYTHONHOME".into(), "old-python".into()),
        ]);
        environment.apply_environment(&mut variables);
        assert_eq!(variables["GOROOT"], "");
        assert_eq!(variables["PYTHONHOME"], "");
        assert!(std::env::split_paths(&variables["PATH"]).any(|path| path == root.join("go/bin")));
    }

    #[test]
    fn maven_configuration_is_shared_without_overriding_task_settings() {
        let root = std::env::temp_dir();
        let environment = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                java_home: Some("jdk-21".into()),
                maven_settings: Some("config/settings.xml".into()),
                ..Default::default()
            },
            &root,
        );
        let task = task::TaskTemplate {
            label: "test".into(),
            command: "mvn".into(),
            args: vec!["test".into()],
            ..Default::default()
        };
        let mut run = task
            .resolve_task("test", &task::TaskContext::default())
            .expect("resolved task")
            .resolved;
        environment
            .apply_run(&mut run, &HashMap::default())
            .expect("project environment");
        assert_eq!(run.args[0], "--settings");
        assert_eq!(
            run.args[1],
            quote_path_for_task(
                &util::paths::normalize_path(&root.join("config/settings.xml")),
                &run.shell,
                false
            )
            .expect("quoted settings path")
        );
        environment
            .apply_run(&mut run, &HashMap::default())
            .expect("project environment");
        assert_eq!(run.args.len(), 3);
        let mut explicit = HashMap::default();
        explicit.insert("JAVA_HOME".into(), "jdk-17".into());
        run.env.insert("JAVA_HOME".into(), "jdk-17".into());
        environment
            .apply_run(&mut run, &explicit)
            .expect("project environment");
        assert_eq!(run.env.get("JAVA_HOME").map(String::as_str), Some("jdk-17"));
    }

    #[gpui::test]
    async fn environment_inherits_per_field_and_can_reset_to_automatic(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let mut store = settings::SettingsStore::test(cx);
            let result = store.set_user_settings(r#"{"project_environment":{"java_home":"global-jdk","node_path":"global-node","smart_mode":true}}"#,cx);
            assert_eq!(result.parse_status,settings::ParseStatus::Success);
            let worktree = settings::WorktreeId::from_usize(1);
            store.set_local_settings(worktree,settings::LocalSettingsPath::InWorktree(RelPath::empty_arc()),settings::LocalSettingsKind::Settings,
                Some(r#"{"project_environment":{"java_home":"workspace-jdk","maven_settings":"settings.xml"}}"#),cx).expect("workspace settings");
            store.set_local_settings(worktree,settings::LocalSettingsPath::InWorktree(RelPath::from_unix_str("backend").expect("path").into()),settings::LocalSettingsKind::Settings,
                Some(r#"{"project_environment":{"java_home":"","smart_mode":false}}"#),cx).expect("subproject settings");
            cx.set_global(store);
            let child = &ProjectSettings::get(Some(SettingsLocation{worktree_id:worktree,path:RelPath::from_unix_str("backend/src/Main.java").expect("path")}),cx).project_environment;
            assert_eq!(child.java_home.as_deref(),Some(""));
            assert_eq!(child.node_path.as_deref(),Some("global-node"));
            assert_eq!(child.maven_settings.as_deref(),Some("settings.xml"));
            assert_eq!(child.smart_mode,Some(false));
            let sibling = &ProjectSettings::get(Some(SettingsLocation{worktree_id:worktree,path:RelPath::from_unix_str("frontend").expect("path")}),cx).project_environment;
            assert_eq!(sibling.java_home.as_deref(),Some("workspace-jdk"));
            assert_eq!(sibling.smart_mode,Some(true));
            assert_eq!(runtime_override(worktree, RelPath::from_unix_str("backend/src/Main.java").unwrap(), "Java", cx).as_deref(), Some(""));
            assert_eq!(runtime_override(worktree, RelPath::from_unix_str("frontend").unwrap(), "Java", cx).as_deref(), Some("workspace-jdk"));
            assert_eq!(runtime_override(worktree, RelPath::from_unix_str("backend").unwrap(), "TypeScript", cx).as_deref(), Some("global-node"));
            assert_eq!(runtime_override(worktree, RelPath::empty(), "Python", cx), None);
        });
    }

    #[gpui::test]
    async fn java_import_uses_project_jdk_and_maven_settings(cx: &mut gpui::TestAppContext) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/project"));
        fs.insert_tree(
            &root,
            json!({"jdk8":{"release":"JAVA_VERSION=\"1.8.0_472\"\n"},"settings.xml":"<settings/>"}),
        )
        .await;
        let fs: Arc<dyn fs::Fs> = fs;
        let environment = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                java_home: Some("jdk8".into()),
                maven_settings: Some("settings.xml".into()),
                ..Default::default()
            },
            &root,
        );
        let mut config =
            json!({"java":{"configuration":{"runtimes":[{"name":"JavaSE-21","default":true}]}}});
        environment
            .apply_lsp("jdtls", &mut config, &fs)
            .await
            .expect("java import configuration");
        assert_eq!(
            config["java"]["configuration"]["runtimes"][0]["default"],
            false
        );
        assert_eq!(
            config["java"]["configuration"]["runtimes"][1]["name"],
            "JavaSE-1.8"
        );
        assert_eq!(
            config["java"]["configuration"]["maven"]["userSettings"],
            json!(root.join("settings.xml"))
        );
        let invalid = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                maven_settings: Some("missing.xml".into()),
                ..Default::default()
            },
            &root,
        );
        assert!(invalid.apply_lsp("jdtls", &mut config, &fs).await.is_err());
    }

    #[gpui::test]
    async fn typescript_sdk_is_shared_by_vue_companion_and_typescript_service(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/project"));
        fs.insert_tree(&root, json!({"sdk":{"tsserver.js":""}}))
            .await;
        let fs: Arc<dyn fs::Fs> = fs;
        let environment = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                typescript_sdk: Some("sdk".into()),
                ..Default::default()
            },
            &root,
        );
        let mut config = json!({"typescript":{"suggest":{"completeFunctionCalls":true}}});
        environment
            .apply_lsp("vtsls", &mut config, &fs)
            .await
            .unwrap();
        assert_eq!(config["typescript"]["tsdk"], json!(root.join("sdk")));
        assert_eq!(config["javascript"]["tsdk"], config["typescript"]["tsdk"]);
        assert_eq!(
            config["typescript"]["suggest"]["completeFunctionCalls"],
            true
        );
        assert_eq!(config["vtsls"]["autoUseWorkspaceTsdk"], true);
        let invalid = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                typescript_sdk: Some("missing".into()),
                ..Default::default()
            },
            &root,
        );
        assert!(invalid.apply_lsp("vtsls", &mut config, &fs).await.is_err());
    }

    #[test]
    fn explicit_maven_settings_and_resolved_task_variables_take_priority() {
        let environment = ResolvedProjectEnvironment::new(
            ProjectEnvironmentSettings {
                java_home: Some("default-jdk".into()),
                maven_settings: Some("default.xml".into()),
                ..Default::default()
            },
            &std::env::temp_dir(),
        );
        let mut context = task::TaskContext::default();
        context
            .task_variables
            .insert(task::VariableName::WorktreeRoot, "custom-jdk".into());
        let template = task::TaskTemplate {
            label: "test".into(),
            command: "mvn".into(),
            args: vec!["-s".into(), "custom.xml".into(), "test".into()],
            env: HashMap::from_iter([("JAVA_HOME".into(), "$LINELOFT_WORKTREE_ROOT".into())]),
            ..Default::default()
        };
        let mut run = template
            .resolve_task("test", &context)
            .expect("resolved task")
            .resolved;
        environment
            .apply_run(&mut run, &template.env)
            .expect("environment");
        assert_eq!(run.args, ["-s", "custom.xml", "test"]);
        assert_eq!(run.env["JAVA_HOME"], "custom-jdk");
    }

    #[test]
    fn configured_paths_are_quoted_for_each_task_shell() {
        let path = Path::new("/SDKs/Java 21/bin/java");
        for program in ["cmd.exe", "powershell.exe", "pwsh.exe", "bash"] {
            let shell = task::Shell::Program(program.into());
            let quoted = quote_path_for_task(path, &shell, true).expect("quoted command");
            assert_ne!(quoted, path.to_string_lossy());
            if matches!(program, "powershell.exe" | "pwsh.exe") {
                assert!(quoted.starts_with('&'));
            }
        }
    }
}
