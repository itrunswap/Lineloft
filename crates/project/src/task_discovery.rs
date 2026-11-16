use crate::task_inventory::TaskSourceKind;
use crate::{
    development_environment::detected_projects, project_settings::ProjectSettings,
    worktree_store::WorktreeStore,
};
use fs::Fs;
use gpui::{App, AppContext as _, Task};
use language::Buffer;
use settings::{Settings as _, SettingsLocation};
use std::{borrow::Cow, path::Path, sync::Arc};
use task::TaskTemplate;
use util::ResultExt as _;

pub(crate) fn discover(
    buffer: Option<&gpui::Entity<Buffer>>,
    worktree_store: Option<&gpui::Entity<WorktreeStore>>,
    cx: &App,
) -> Task<Vec<(TaskSourceKind, TaskTemplate)>> {
    let mut worktrees = worktree_store
        .into_iter()
        .flat_map(|store| store.read(cx).visible_worktrees(cx))
        .collect::<Vec<_>>();
    if let Some(file) = buffer.and_then(|buffer| crate::File::from_dyn(buffer.read(cx).file()))
        && !worktrees.contains(&file.worktree)
    {
        worktrees.push(file.worktree.clone());
    }
    let mut directories = Vec::new();
    for worktree in worktrees {
        let worktree = worktree.read(cx);
        let (Some(local), Some(root)) = (worktree.as_local(), worktree.root_dir()) else {
            continue;
        };
        for project in detected_projects(&worktree.snapshot()) {
            let environment = ProjectSettings::get(
                Some(SettingsLocation {
                    worktree_id: worktree.id(),
                    path: &project.path,
                }),
                cx,
            )
            .project_environment
            .clone();
            if environment.discover_tasks == Some(false) {
                continue;
            }
            directories.push((local.fs().clone(), root.clone(), project, environment));
        }
    }
    cx.background_spawn(async move {
        let mut candidates = Vec::new();
        for (fs, root, project, environment) in directories {
            let directory = root.join(project.path.as_std_path());
            let cwd = directory.to_string_lossy().into_owned();
            let mut tasks = discover_directory(&fs, &directory, &root, &cwd, true).await;
            for task in &mut tasks {
                if task.label.starts_with("Python:")
                    && environment
                        .python_path
                        .as_ref()
                        .is_some_and(|value| !value.trim().is_empty())
                {
                    if task.command == "uv"
                        && task.args.starts_with(&["run".into(), "python".into()])
                    {
                        task.args.drain(0..2);
                    }
                    task.command = "python".into();
                }
                if environment.prefer_wrapper == Some(false) {
                    if task.label.starts_with("Maven:") {
                        task.command = "mvn".into();
                    }
                    if task.label.starts_with("Gradle:") {
                        task.command = "gradle".into();
                    }
                }
                if task.args.first().is_some_and(|arg| arg == "run")
                    && matches!(task.command.as_str(), "npm" | "pnpm" | "yarn" | "bun")
                    && let Some(manager) = environment
                        .package_manager
                        .as_deref()
                        .filter(|value| !value.trim().is_empty())
                {
                    let manager_path = std::path::Path::new(manager);
                    let manager_path = if manager_path.components().count() > 1 {
                        root.join(manager_path)
                    } else {
                        manager_path.to_path_buf()
                    };
                    if let Some(command) = crate::development_environment::quote_path_for_task(
                        &manager_path,
                        &task.shell,
                        true,
                    )
                    .log_err()
                    {
                        task.command = command;
                        task.label = format!(
                            "{manager} run {}",
                            task.args.get(1).map(String::as_str).unwrap_or_default()
                        );
                    }
                }
                let project_name = if project.path.is_empty() {
                    root.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Workspace".into())
                } else {
                    project.path.as_unix_str().to_owned()
                };
                task.label.push_str(&format!(" · {project_name}"));
            }
            candidates.extend(tasks.into_iter().map(|task| {
                (
                    TaskSourceKind::Worktree {
                        id: project.worktree_id,
                        directory_in_worktree: project.path.clone(),
                        id_base: Cow::Owned(format!(
                            "manifest:{}:{}",
                            project.worktree_id.to_usize(),
                            project.path.as_unix_str()
                        )),
                    },
                    task,
                )
            }));
        }
        candidates
    })
}

async fn discover_directory(
    fs: &Arc<dyn Fs>,
    directory: &Path,
    root: &Path,
    cwd: &str,
    include_node: bool,
) -> Vec<TaskTemplate> {
    let mut tasks = Vec::new();
    if fs.is_file(&directory.join("pom.xml")).await {
        let wrapper = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };
        let command = wrapper_command(fs, directory, root, wrapper)
            .await
            .unwrap_or_else(|| "mvn".into());
        tasks.push(candidate("Maven: Test", &command, &["-B", "test"], cwd));
        tasks.push(candidate(
            "Maven: Package",
            &command,
            &["-B", "package"],
            cwd,
        ));
        if fs.load(&directory.join("pom.xml")).await.is_ok_and(|pom| {
            pom.contains("spring-boot")
                && !pom
                    .chars()
                    .filter(|character| !character.is_whitespace())
                    .collect::<String>()
                    .contains("<packaging>pom</packaging>")
        }) {
            let mut run = candidate(
                "Maven: Spring Boot Run",
                &command,
                &["spring-boot:run"],
                cwd,
            );
            run.java = Some(task::JavaLaunch {
                module: Some(
                    directory
                        .strip_prefix(root)
                        .unwrap_or(directory)
                        .to_string_lossy()
                        .into_owned(),
                ),
                ..Default::default()
            });
            run.literal_args = true;
            tasks.push(run);
        }
    }
    if fs.is_file(&directory.join("build.gradle")).await
        || fs.is_file(&directory.join("build.gradle.kts")).await
    {
        let wrapper = if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        };
        let command = wrapper_command(fs, directory, root, wrapper)
            .await
            .unwrap_or_else(|| "gradle".into());
        tasks.push(candidate(
            "Gradle: Test",
            &command,
            &["--no-daemon", "test"],
            cwd,
        ));
        tasks.push(candidate(
            "Gradle: Build",
            &command,
            &["--no-daemon", "build"],
            cwd,
        ));
        for manifest in ["build.gradle", "build.gradle.kts"] {
            if let Ok(build) = fs.load(&directory.join(manifest)).await {
                if build.contains("org.springframework.boot") {
                    tasks.push(candidate(
                        "Gradle: Spring Boot Run",
                        &command,
                        &["bootRun"],
                        cwd,
                    ));
                } else if build.contains("application") {
                    tasks.push(candidate("Gradle: Run", &command, &["run"], cwd));
                }
                break;
            }
        }
    }
    if fs.is_file(&directory.join("go.mod")).await {
        tasks.push(candidate(
            "Go: Test Package Tree",
            "go",
            &["test", "-json", "./..."],
            cwd,
        ));
        tasks.push(candidate(
            "Go: Build Package Tree",
            "go",
            &["build", "./..."],
            cwd,
        ));
    }
    if fs.is_file(&directory.join("pyproject.toml")).await
        || fs.is_file(&directory.join("requirements.txt")).await
        || fs.is_file(&directory.join("setup.py")).await
        || fs.is_file(&directory.join("environment.yml")).await
        || fs.is_file(&directory.join("environment.yaml")).await
    {
        let report = ".novcode/test-results/pytest.xml";
        let mut test = candidate(
            "Python: Test",
            "python",
            &["-m", "pytest", "--junitxml", report],
            cwd,
        );
        if fs.is_file(&directory.join("uv.lock")).await {
            test.command = "uv".into();
            test.args.splice(0..0, ["run".into(), "python".into()]);
        } else {
            let interpreter = directory.join(if cfg!(windows) {
                ".venv/Scripts/python.exe"
            } else {
                ".venv/bin/python"
            });
            if fs.is_file(&interpreter).await {
                if let Some(command) = crate::development_environment::quote_path_for_task(
                    &interpreter,
                    &test.shell,
                    true,
                )
                .log_err()
                {
                    test.command = command;
                }
            }
        }
        test.test_report = Some(task::test_report::TestReportConfig {
            format: task::test_report::TestReportFormat::Junit,
            path: Some(report.into()),
        });
        tasks.push(test);
    }
    if include_node && fs.is_file(&directory.join("package.json")).await {
        match fs
            .load(&directory.join("package.json"))
            .await
            .and_then(|text| Ok(serde_json::from_str::<serde_json::Value>(&text)?))
        {
            Ok(package) => {
                let manager = package_manager(fs, directory, root).await;
                if let Some(scripts) = package.get("scripts").and_then(|value| value.as_object()) {
                    for (script, value) in scripts {
                        if value.is_string() && safe_script_name(script) {
                            tasks.push(candidate(
                                &format!("{manager} run {script}"),
                                manager,
                                &["run", script],
                                cwd,
                            ));
                        }
                    }
                }
            }
            Err(error) => log::warn!(
                "Cannot discover package tasks at {}: {error:#}",
                directory.display()
            ),
        }
    }
    tasks
}

async fn wrapper_command(
    fs: &Arc<dyn Fs>,
    directory: &Path,
    root: &Path,
    wrapper: &str,
) -> Option<String> {
    for (depth, ancestor) in directory
        .ancestors()
        .take(32)
        .take_while(|path| path.starts_with(root))
        .enumerate()
    {
        if fs.is_file(&ancestor.join(wrapper)).await {
            let prefix = if depth == 0 {
                "./".into()
            } else {
                "../".repeat(depth)
            };
            let command = format!("{prefix}{wrapper}");
            return Some(if cfg!(windows) {
                command.replace('/', "\\")
            } else {
                command
            });
        }
    }
    None
}

async fn package_manager(fs: &Arc<dyn Fs>, directory: &Path, root: &Path) -> &'static str {
    for ancestor in directory
        .ancestors()
        .take(32)
        .take_while(|path| path.starts_with(root))
    {
        let manifest = ancestor.join("package.json");
        if fs.is_file(&manifest).await {
            match fs
                .load(&manifest)
                .await
                .and_then(|text| Ok(serde_json::from_str::<serde_json::Value>(&text)?))
            {
                Ok(package) => match package
                    .get("packageManager")
                    .and_then(|value| value.as_str())
                    .and_then(|value| value.split('@').next())
                {
                    Some("npm") => return "npm",
                    Some("pnpm") => return "pnpm",
                    Some("yarn") => return "yarn",
                    Some("bun") => return "bun",
                    _ => {}
                },
                Err(error) => log::warn!(
                    "Cannot read package manager at {}: {error:#}",
                    manifest.display()
                ),
            }
        }
        for (lock, manager) in [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
            ("package-lock.json", "npm"),
        ] {
            if fs.is_file(&ancestor.join(lock)).await {
                return manager;
            }
        }
    }
    "npm"
}

fn safe_script_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, ':' | '_' | '-' | '.' | '/')
        })
}

fn candidate(label: &str, command: &str, args: &[&str], cwd: &str) -> TaskTemplate {
    let report = match label {
        "Maven: Test" => Some((
            task::test_report::TestReportFormat::Junit,
            Some("**/target/surefire-reports/*.xml"),
        )),
        "Gradle: Test" => Some((
            task::test_report::TestReportFormat::Junit,
            Some("**/build/test-results/**/*.xml"),
        )),
        "Go: Test Package Tree" => Some((task::test_report::TestReportFormat::GoJson, None)),
        _ => None,
    };
    TaskTemplate {
        test_report: report.map(|(format, path)| task::test_report::TestReportConfig {
            format,
            path: path.map(str::to_owned),
        }),
        label: label.into(),
        command: command.into(),
        args: args.iter().map(|argument| (*argument).into()).collect(),
        cwd: Some(cwd.into()),
        show_command: true,
        show_summary: true,
        save: task::SaveStrategy::All,
        ..TaskTemplate::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[gpui::test]
    async fn workspace_discovery_without_an_editor_respects_subproject_settings(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let store = settings::SettingsStore::test(cx);
            cx.set_global(store);
        });
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/workspace with spaces"));
        fs.insert_tree(&root,serde_json::json!({
            "mvnw":"", "mvnw.cmd":"",
            ".novcode":{"settings.json":r#"{"project_environment":{"prefer_wrapper":false}}"#},
            "backend":{"pom.xml":"<spring-boot/>"},
            "frontend":{"package.json":r#"{"scripts":{"dev":"vite"},"packageManager":"pnpm@10.0.0"}"#},
            "python":{"pyproject.toml":"", "uv.lock":"", ".novcode":{"settings.json":r#"{"project_environment":{"python_path":"python.exe"}}"#}},
            "disabled":{"go.mod":"module example", ".novcode":{"settings.json":r#"{"project_environment":{"discover_tasks":false}}"#}},
            "node_modules":{"hidden":{"package.json":r#"{"scripts":{"do-not-run":"bad"}}"#}}
        })).await;
        let project = crate::Project::test(fs, [root.as_path()], cx).await;
        cx.run_until_parked();
        let store = project.read_with(cx, |project, _| project.worktree_store());
        let tasks = cx.update(|cx| discover(None, Some(&store), cx)).await;
        assert!(
            tasks
                .iter()
                .any(|(_, task)| task.label == "Maven: Spring Boot Run · backend"
                    && task.command == "mvn")
        );
        assert!(
            tasks
                .iter()
                .any(|(_, task)| task.label == "pnpm run dev · frontend")
        );
        assert!(
            tasks
                .iter()
                .any(|(_, task)| task.label == "Python: Test · python"
                    && task.command == "python"
                    && task.args.first().map(String::as_str) == Some("-m"))
        );
        assert!(
            !tasks
                .iter()
                .any(|(_, task)| task.label.contains("disabled")
                    || task.label.contains("do-not-run"))
        );
        assert!(tasks.iter().all(|(_, task)| {
            task.cwd
                .as_ref()
                .is_some_and(|cwd| Path::new(cwd).is_absolute())
        }));
        let projects = project.read_with(cx, |project, cx| project.detected_projects(cx));
        assert_eq!(projects.len(), 4);
    }

    #[gpui::test]
    async fn discovery_prefers_wrappers_and_never_executes_manifest_scripts(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/project"));
        fs.insert_tree(&root, serde_json::json!({
            "pom.xml":"", "mvnw":"", "mvnw.cmd":"", "build.gradle.kts":"", "gradlew":"", "gradlew.bat":"",
            "package.json":r#"{"packageManager":"pnpm@9.0.0","scripts":{"test":"echo test","dev;echo bad":"danger","--bad":"danger"}}"#
        })).await;
        let fs: Arc<dyn Fs> = fs;
        let tasks = discover_directory(&fs, &root, &root, "$ZED_WORKTREE_ROOT", true).await;
        assert_eq!(tasks.len(), 5);
        assert!(tasks[0].command.replace('\\', "/").starts_with("./mvnw"));
        assert!(tasks[2].command.replace('\\', "/").starts_with("./gradlew"));
        assert_eq!(tasks[4].command, "pnpm");
        assert_eq!(tasks[4].args, ["run", "test"]);
        assert!(
            tasks
                .iter()
                .all(|task| task.show_command && !task.allow_concurrent_runs)
        );
    }

    #[gpui::test]
    async fn submodules_use_ancestor_wrappers_and_workspace_package_manager(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/workspace with spaces"));
        fs.insert_tree(&root, serde_json::json!({
            "mvnw": "", "mvnw.cmd": "", "gradlew": "", "gradlew.bat": "",
            "package.json": r#"{"packageManager":"yarn@4.9.2"}"#,
            "packages": {"app": {"pom.xml":"", "build.gradle.kts":"", "package.json":r#"{"scripts":{"test":"vitest"}}"#}}
        })).await;
        let fs: Arc<dyn Fs> = fs;
        let directory = root.join("packages/app");
        let tasks = discover_directory(
            &fs,
            &directory,
            &root,
            "$ZED_WORKTREE_ROOT/packages/app",
            true,
        )
        .await;
        assert!(
            tasks[0]
                .command
                .replace('\\', "/")
                .starts_with("../../mvnw")
        );
        assert!(
            tasks[2]
                .command
                .replace('\\', "/")
                .starts_with("../../gradlew")
        );
        assert_eq!(tasks[4].command, "yarn");
        assert!(
            tasks
                .iter()
                .all(|task| task.save == task::SaveStrategy::All)
        );
        let tasks =
            discover_directory(&fs, &directory, &directory, "$ZED_WORKTREE_ROOT", true).await;
        assert_eq!(tasks[0].command, "mvn");
        assert_eq!(tasks[2].command, "gradle");
        assert_eq!(tasks[4].command, "npm");
    }

    #[gpui::test]
    async fn nested_package_manager_overrides_ancestor(cx: &mut gpui::TestAppContext) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/project"));
        fs.insert_tree(
            &root,
            serde_json::json!({"yarn.lock":"", "child":{"package-lock.json":""}}),
        )
        .await;
        let fs: Arc<dyn Fs> = fs;
        assert_eq!(
            package_manager(&fs, &root.join("child"), &root).await,
            "npm"
        );
    }
}
