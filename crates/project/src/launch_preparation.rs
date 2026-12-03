use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result, bail};
use fs::Fs;
use task::{
    BeforeLaunch, BuildTaskDefinition, DebugScenario, LaunchStep, SaveStrategy, Shell,
    ShellBuilder, SpawnInTerminal, TaskContext, TaskTemplate,
};

use crate::{
    development_environment::ResolvedProjectEnvironment, development_project::maven_modules,
};

pub async fn prepare_run(
    fs: &Arc<dyn Fs>,
    root: &Path,
    environment: Option<&ResolvedProjectEnvironment>,
    template: &TaskTemplate,
    context: &TaskContext,
    mut run: SpawnInTerminal,
    is_windows: bool,
) -> Result<SpawnInTerminal> {
    let java_maven = crate::java_launch::configure_run(
        fs,
        root,
        environment,
        template,
        context,
        &mut run,
        is_windows,
    )
    .await?;
    if (is_maven_command(&template.command) || java_maven)
        && run.args.iter().any(|arg| arg == "spring-boot:run")
    {
        let directory = run.cwd.as_deref().unwrap_or(root);
        let module = maven_directory(&run.args, directory);
        let manifest = module.join("pom.xml");
        if fs.is_file(&manifest).await {
            let pom = crate::java_launch::read_source(fs, &manifest).await?;
            anyhow::ensure!(
                !maven_is_aggregator(&pom)?,
                "{} is an aggregator POM, not a runnable application. Open Run Configuration and choose the application module containing the main class. The working directory can remain the workspace root.",
                module.display()
            );
        }
    }
    let steps = match &template.before_launch {
        BeforeLaunch::Disabled => return Ok(run),
        BeforeLaunch::Automatic => {
            if (!is_maven_command(&template.command) && !java_maven)
                || !run
                    .args
                    .iter()
                    .any(|arg| matches!(arg.as_str(), "spring-boot:run" | "exec:exec"))
            {
                return Ok(run);
            }
            // A user-specified reactor selection is already an explicit build strategy.
            if run.args.iter().any(|arg| {
                matches!(arg.as_str(), "-pl" | "--projects") || arg.starts_with("--projects=")
            }) {
                return Ok(run);
            }
            let directory = run.cwd.as_deref().unwrap_or(root);
            let module = maven_directory(&run.args, directory);
            let build_root = maven_root(fs, &module, root).await?;
            if build_root == module && !java_maven {
                return Ok(run);
            }
            vec![maven_build(&run, &module, &build_root)?]
        }
        BeforeLaunch::Custom { steps } => {
            anyhow::ensure!(steps.len() <= 32, "Use at most 32 before-launch steps.");
            let mut resolved = Vec::new();
            for step in steps {
                let step_template = step_template(step, run.cwd.as_deref().unwrap_or(root));
                let mut step = step_template
                    .resolve_task("before-launch", context)
                    .context("A before-launch step is empty or contains unresolved variables")?
                    .resolved;
                if let Some(cwd) = &step.cwd {
                    step.cwd = Some(util::paths::normalize_path(
                        &run.cwd.as_deref().unwrap_or(root).join(cwd),
                    ));
                }
                step.env = run.env.clone();
                step.shell = run.shell.clone();
                if let Some(environment) = environment {
                    environment.apply_run(&mut step, &template.env)?;
                }
                resolved.push(step);
            }
            resolved
        }
    };
    if !steps.is_empty() {
        let (shell, script, label) = launch_script(&steps, &run, is_windows)?;
        run.shell = shell;
        run.command = Some(script);
        run.args.clear();
        run.literal_args = false;
        run.command_label = label;
    }
    Ok(run)
}

fn step_template(step: &LaunchStep, directory: &Path) -> TaskTemplate {
    TaskTemplate {
        label: "Before launch".into(),
        command: step.command.clone(),
        args: step.args.clone(),
        literal_args: true,
        cwd: Some(
            step.cwd
                .as_deref()
                .map(|path| {
                    if path.starts_with('$') {
                        path.to_owned()
                    } else {
                        directory.join(path).to_string_lossy().into_owned()
                    }
                })
                .unwrap_or_else(|| directory.to_string_lossy().into_owned()),
        ),
        before_launch: BeforeLaunch::Disabled,
        save: SaveStrategy::All,
        ..Default::default()
    }
}

pub async fn debug_build(
    fs: &Arc<dyn Fs>,
    root: &Path,
    directories: &[PathBuf],
    scenario: &DebugScenario,
    prefer_wrapper: bool,
) -> Result<Option<BuildTaskDefinition>> {
    if scenario.config["request"] == "attach" {
        return Ok(None);
    }
    match &scenario.before_launch {
        BeforeLaunch::Disabled => return Ok(None),
        BeforeLaunch::Custom { steps } => {
            anyhow::ensure!(steps.len() <= 32, "Use at most 32 before-launch steps.");
            let Some((last, preceding)) = steps.split_last() else {
                return Ok(None);
            };
            let directory = scenario.config["cwd"]
                .as_str()
                .map(|path| root.join(path))
                .unwrap_or_else(|| root.to_owned());
            let mut template = step_template(last, &directory);
            template.before_launch = BeforeLaunch::Custom {
                steps: preceding
                    .iter()
                    .map(|step| LaunchStep {
                        cwd: step_template(step, &directory).cwd,
                        ..step.clone()
                    })
                    .collect(),
            };
            if let Some(env) = scenario.config.get("env") {
                template.env = serde_json::from_value(env.clone())
                    .context("Environment variables must have string values")?;
            }
            return Ok(Some(BuildTaskDefinition::Template {
                task_template: template,
                locator_name: None,
            }));
        }
        BeforeLaunch::Automatic => {}
    }
    if scenario.build.is_some() || scenario.adapter.as_ref() != "Java" {
        return Ok(scenario.build.clone());
    }
    let main = scenario.config["mainClass"].as_str().unwrap_or_default();
    let mut matching = Vec::new();
    if !main.is_empty() && !main.contains(['/', '\\', '$']) {
        let class_path = main.replace('.', "/");
        for directory in directories {
            if fs.is_file(&directory.join("pom.xml")).await
                && (fs
                    .is_file(&directory.join(format!("src/main/java/{class_path}.java")))
                    .await
                    || fs
                        .is_file(&directory.join(format!("src/main/kotlin/{class_path}.kt")))
                        .await)
            {
                matching.push(directory.clone());
            }
        }
    }
    if matching.len() > 1 {
        let configured = scenario.config["cwd"].as_str().map(|path| root.join(path));
        matching.retain(|directory| configured.as_ref() == Some(directory));
        anyhow::ensure!(
            matching.len() == 1,
            "This main class exists in several modules. Choose its working directory in the run configuration."
        );
    }
    let directory = matching
        .into_iter()
        .next()
        .or_else(|| scenario.config["cwd"].as_str().map(|path| root.join(path)))
        .unwrap_or_else(|| root.to_owned());
    if !fs.is_file(&directory.join("pom.xml")).await {
        return Ok(None);
    }
    let build_root = maven_root(fs, &directory, root).await?;
    let wrapper = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };
    let command = if prefer_wrapper && fs.is_file(&build_root.join(wrapper)).await {
        build_root.join(wrapper).to_string_lossy().into_owned()
    } else {
        "mvn".into()
    };
    let template = TaskTemplate {
        label: format!("Build {}", scenario.label),
        command,
        literal_args: true,
        cwd: Some(directory.to_string_lossy().into_owned()),
        env: scenario
            .config
            .get("env")
            .map(|env| serde_json::from_value(env.clone()))
            .transpose()?
            .unwrap_or_default(),
        save: SaveStrategy::All,
        before_launch: BeforeLaunch::Disabled,
        ..Default::default()
    };
    let run = template
        .resolve_task("java-build", &TaskContext::default())
        .context("Could not prepare Java build")?
        .resolved;
    let build = maven_build(&run, &directory, &build_root)?;
    Ok(Some(BuildTaskDefinition::Template {
        task_template: TaskTemplate {
            args: build.args,
            ..template
        },
        locator_name: None,
    }))
}

fn is_maven_command(command: &str) -> bool {
    let normalized = command
        .trim()
        .trim_start_matches('&')
        .trim()
        .trim_matches(['\'', '"'])
        .replace('\\', "/");
    matches!(
        normalized.rsplit('/').next(),
        Some("mvn" | "mvn.cmd" | "mvn.bat" | "mvnw" | "mvnw.cmd")
    )
}

fn maven_directory(args: &[String], directory: &Path) -> PathBuf {
    let file = args
        .windows(2)
        .find(|pair| matches!(pair[0].as_str(), "-f" | "--file"))
        .map(|pair| pair[1].as_str())
        .or_else(|| args.iter().find_map(|arg| arg.strip_prefix("--file=")));
    let path = file
        .map(|file| directory.join(file.trim_matches(['\'', '"'])))
        .unwrap_or_else(|| directory.to_owned());
    util::paths::normalize_path(if path.file_name().is_some_and(|name| name == "pom.xml") {
        path.parent().unwrap_or(directory)
    } else {
        &path
    })
}

pub async fn maven_root(fs: &Arc<dyn Fs>, module: &Path, workspace: &Path) -> Result<PathBuf> {
    let mut build_root = util::paths::normalize_path(module);
    for directory in module
        .ancestors()
        .skip(1)
        .take_while(|directory| directory.starts_with(workspace))
    {
        let manifest = directory.join("pom.xml");
        if !fs.is_file(&manifest).await {
            continue;
        }
        let metadata = fs
            .metadata(&manifest)
            .await?
            .context("Maven manifest disappeared")?;
        anyhow::ensure!(
            metadata.len <= 2 * 1024 * 1024,
            "Maven manifest exceeds 2 MB: {}",
            manifest.display()
        );
        let modules = maven_modules(&fs.load(&manifest).await?)
            .with_context(|| format!("Invalid Maven manifest: {}", manifest.display()))?;
        if modules.into_iter().any(|name| {
            !name.contains("${") && util::paths::normalize_path(&directory.join(name)) == build_root
        }) {
            build_root = directory.to_owned();
        }
    }
    Ok(build_root)
}

fn maven_build(run: &SpawnInTerminal, module: &Path, root: &Path) -> Result<SpawnInTerminal> {
    let mut args = Vec::new();
    let mut input = run.args.iter();
    while let Some(arg) = input.next() {
        if matches!(arg.as_str(), "-f" | "--file") {
            input.next();
            continue;
        }
        if arg.starts_with("--file=")
            || matches!(arg.as_str(), "spring-boot:run" | "exec:exec")
            || arg.trim_matches(['\'', '"']).starts_with("-Dexec.")
            || arg
                .trim_matches(['\'', '"'])
                .starts_with("-Dspring-boot.run.")
        {
            continue;
        }
        if matches!(
            arg.as_str(),
            "-s" | "--settings"
                | "-gs"
                | "--global-settings"
                | "-P"
                | "--activate-profiles"
                | "-T"
                | "--threads"
        ) {
            args.push(arg.clone());
            args.push(input.next().context("Missing Maven option value")?.clone());
        } else if arg.starts_with('-') {
            args.push(arg.clone());
        } else {
            bail!(
                "Automatic preparation cannot combine additional Maven goals. Configure before-launch steps in the run configuration."
            )
        }
    }
    let quote = |path: &Path| -> Result<String> {
        if run.literal_args {
            Ok(path.to_string_lossy().into_owned())
        } else {
            crate::development_environment::quote_path_for_task(path, &run.shell, false)
        }
    };
    args.extend(["-f".into(), quote(&root.join("pom.xml"))?]);
    if root != module {
        args.extend([
            "-pl".into(),
            quote(
                module
                    .strip_prefix(root)
                    .context("Application module is outside its Maven build root")?,
            )?,
            "-am".into(),
        ]);
    }
    if !args
        .iter()
        .any(|arg| arg.starts_with("-Dmaven.test.skip=") || arg.starts_with("-DskipTests"))
    {
        args.push(run_argument(
            run,
            if run
                .args
                .iter()
                .any(|arg| arg == "-Dexec.classpathScope=test")
            {
                "-DskipTests=true"
            } else {
                "-Dmaven.test.skip=true"
            },
        )?);
    }
    args.push("install".into());
    Ok(SpawnInTerminal {
        args,
        command_label: String::new(),
        ..run.clone()
    })
}

pub(crate) fn run_argument(run: &SpawnInTerminal, value: &str) -> Result<String> {
    if run.literal_args {
        return Ok(value.to_owned());
    }
    ShellBuilder::new(&run.shell, cfg!(windows))
        .kind()
        .try_quote(value)
        .map(|value| value.into_owned())
        .context("Cannot quote generated launch argument for the selected shell")
}

pub fn maven_is_aggregator(text: &str) -> Result<bool> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_str(text);
    let mut elements = Vec::new();
    loop {
        match reader.read_event()? {
            Event::Start(element) => {
                let name = element.local_name();
                if name.as_ref() == b"packaging" && elements == [b"project".to_vec()] {
                    return Ok(reader.read_text(element.name())?.xml10_content()?.trim() == "pom");
                }
                elements.push(name.as_ref().to_vec());
            }
            Event::End(_) => {
                elements.pop();
            }
            Event::DocType(_) => bail!("DOCTYPE is not supported in Maven launch inspection"),
            Event::Eof => return Ok(false),
            _ => {}
        }
    }
}

fn launch_script(
    steps: &[SpawnInTerminal],
    run: &SpawnInTerminal,
    is_windows: bool,
) -> Result<(Shell, String, String)> {
    let quote = |value: &str| {
        if is_windows {
            format!("'{}'", value.replace('\'', "''"))
        } else {
            format!("'{}'", value.replace('\'', "'\\''"))
        }
    };
    let mut script = if is_windows {
        "$ErrorActionPreference = 'Stop'; try { ".to_owned()
    } else {
        String::new()
    };
    let mut labels = Vec::new();
    for (index, step) in steps.iter().chain(std::iter::once(run)).enumerate() {
        let command = step.command.clone().context("Missing launch command")?;
        let display = std::iter::once(command.as_str())
            .chain(step.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        let phase = if index < steps.len() {
            format!("[Build {}/{}]", index + 1, steps.len())
        } else {
            "[Run]".into()
        };
        let message = format!("{phase} {display}");
        labels.push(message.clone());
        let builder = ShellBuilder::new(&step.shell, is_windows).non_interactive();
        let (program, args) = if step.literal_args {
            builder.literal_args().build(Some(command), &step.args)
        } else {
            builder.build_no_quote(Some(command), &step.args)
        };
        let invocation = std::iter::once(program.as_str())
            .chain(args.iter().map(String::as_str))
            .map(&quote)
            .collect::<Vec<_>>()
            .join(" ");
        if is_windows {
            script.push_str(&format!("Write-Output {}; ", quote(&message)));
            if let Some(cwd) = &step.cwd {
                script.push_str(&format!(
                    "Set-Location -LiteralPath {}; ",
                    quote(&cwd.to_string_lossy())
                ));
            }
            script.push_str(&format!("$global:LASTEXITCODE = 0; & {invocation}; $lineloftExit = $LASTEXITCODE; if (-not $?) {{ if ($lineloftExit -eq 0) {{ $lineloftExit = 1 }} }}; if ($lineloftExit -ne 0) {{ Write-Output 'Launch stopped: the preceding step failed.'; exit $lineloftExit }}; "));
        } else {
            script.push_str(&format!("printf '%s\\n' {}; (", quote(&message)));
            if let Some(cwd) = &step.cwd {
                script.push_str(&format!("cd {} && ", quote(&cwd.to_string_lossy())));
            }
            script.push_str(&format!("{invocation}); lineloft_exit=$?; if [ \"$lineloft_exit\" -ne 0 ]; then printf '%s\\n' 'Launch stopped: the preceding step failed.'; exit \"$lineloft_exit\"; fi; "));
        }
    }
    if is_windows {
        script.push_str("exit 0 } catch { Write-Output $_; exit 1 }");
    }
    let shell = if is_windows {
        Shell::WithArguments {
            program: "powershell.exe".into(),
            args: vec!["-NoProfile".into(), "-NonInteractive".into()],
            title_override: None,
        }
    } else {
        Shell::Program("/bin/sh".into())
    };
    Ok((shell, script, labels.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    async fn maven_uses_declared_reactor_and_preserves_settings_and_profiles(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/workspace with spaces"));
        fs.insert_tree(&root, serde_json::json!({
            "pom.xml": "<project><modules><module>backend</module></modules></project>",
            "backend": {"pom.xml": "<project><modules><module>app</module><module>repository</module></modules></project>", "app":{"pom.xml":"<project/>"}, "repository":{"pom.xml":"<project/>"}},
            "independent": {"pom.xml":"<project><parent><relativePath>../pom.xml</relativePath></parent></project>"}
        })).await;
        let fs: Arc<dyn Fs> = fs;
        let module = root.join("backend/app");
        assert_eq!(maven_root(&fs, &module, &root).await.unwrap(), root);
        assert_eq!(
            maven_root(&fs, &root.join("independent"), &root)
                .await
                .unwrap(),
            root.join("independent")
        );
        let run = TaskTemplate {
            label: "app".into(),
            command: "mvn".into(),
            args: vec![
                "--settings".into(),
                "custom settings.xml".into(),
                "-Plocal".into(),
                "spring-boot:run".into(),
            ],
            literal_args: true,
            cwd: Some(module.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let resolved = run
            .resolve_task("test", &TaskContext::default())
            .unwrap()
            .resolved;
        let build = maven_build(&resolved, &module, &root).unwrap();
        assert!(
            build
                .args
                .windows(2)
                .any(|args| args == ["--settings", "custom settings.xml"])
        );
        assert!(build.args.contains(&"-Plocal".into()));
        assert!(build.args.contains(&"-am".into()));
        assert_eq!(build.args.last().unwrap(), "install");
        assert!(!build.args.contains(&"clean".into()));
        let prepared = prepare_run(
            &fs,
            &root,
            None,
            &run,
            &TaskContext::default(),
            resolved.clone(),
            cfg!(windows),
        )
        .await
        .unwrap();
        assert!(prepared.command_label.contains("[Build 1/1]"));
        assert!(prepared.command_label.contains("[Run]"));
        assert_eq!(prepared.id, resolved.id);
        let disabled = TaskTemplate {
            before_launch: BeforeLaunch::Disabled,
            ..run
        };
        assert_eq!(
            prepare_run(
                &fs,
                &root,
                None,
                &disabled,
                &TaskContext::default(),
                resolved.clone(),
                cfg!(windows)
            )
            .await
            .unwrap(),
            resolved
        );
    }

    #[gpui::test]
    async fn java_debug_finds_main_module_without_using_the_active_editor(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/java workspace"));
        fs.insert_tree(&root, serde_json::json!({
            "pom.xml":"<project><modules><module>service</module><module>common</module></modules></project>",
            "service":{"pom.xml":"<project/>","src":{"main":{"java":{"example":{"Main.java":"class Main {}"}}}}},
            "common":{"pom.xml":"<project/>"}, "mvnw":"", "mvnw.cmd":""
        })).await;
        let fs: Arc<dyn Fs> = fs;
        let scenario = DebugScenario {
            before_launch: BeforeLaunch::Automatic,
            adapter: "Java".into(),
            label: "Main".into(),
            build: None,
            tcp_connection: None,
            config: serde_json::json!({"request":"launch", "mainClass":"example.Main", "cwd":root}),
        };
        let directories = vec![root.clone(), root.join("service"), root.join("common")];
        let Some(BuildTaskDefinition::Template { task_template, .. }) =
            debug_build(&fs, &root, &directories, &scenario, true)
                .await
                .unwrap()
        else {
            panic!("expected automatic build")
        };
        assert_eq!(task_template.cwd.as_deref(), root.join("service").to_str());
        assert!(
            task_template
                .args
                .windows(2)
                .any(|pair| pair == ["-pl", "service"])
        );
        let Some(BuildTaskDefinition::Template { task_template, .. }) =
            debug_build(&fs, &root, &directories, &scenario, false)
                .await
                .unwrap()
        else {
            panic!("expected local Maven build")
        };
        assert_eq!(task_template.command, "mvn");
        let attach = DebugScenario {
            config: serde_json::json!({"request":"attach"}),
            ..scenario
        };
        assert!(
            debug_build(&fs, &root, &directories, &attach, true)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[cfg(windows)]
    #[test]
    fn preparation_failure_prevents_launch_and_success_preserves_arguments_and_cwd() {
        let directory = tempfile::Builder::new()
            .prefix("lineloft launch ' spaces ")
            .tempdir()
            .unwrap();
        let marker = directory.path().join("ran.txt");
        let shell = Shell::Program("powershell.exe".into());
        let run = SpawnInTerminal {
            command: Some("powershell.exe".into()),
            args: vec![
                "-NoProfile".into(),
                "-Command".into(),
                "[IO.File]::WriteAllText((Join-Path (Get-Location) 'ran.txt'), 'a b;$literal')"
                    .into(),
            ],
            literal_args: true,
            shell: shell.clone(),
            cwd: Some(directory.path().to_owned()),
            ..Default::default()
        };
        for build_shell in [shell, Shell::Program("cmd.exe".into())] {
            for code in [7, 0] {
                let step = SpawnInTerminal {
                    command: Some(format!("exit {code}")),
                    shell: build_shell.clone(),
                    cwd: run.cwd.clone(),
                    ..Default::default()
                };
                let (shell, script, _) = launch_script(&[step], &run, true).unwrap();
                let (program, args) = ShellBuilder::new(&shell, true)
                    .non_interactive()
                    .build_no_quote(Some(script), &[]);
                let output = util::command::new_std_command(program)
                    .args(args)
                    .output()
                    .unwrap();
                assert_eq!(
                    output.status.code(),
                    Some(code),
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(marker.exists(), code == 0);
                if code == 0 {
                    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "a b;$literal");
                    std::fs::remove_file(&marker).unwrap();
                }
            }
        }
    }

    #[gpui::test]
    async fn custom_steps_resolve_worktree_variables_and_keep_the_application_directory(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs: Arc<dyn Fs> = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/workspace"));
        let directory = root.join("app");
        let context = TaskContext {
            task_variables: [(
                task::VariableName::WorktreeRoot,
                root.to_string_lossy().into_owned(),
            )]
            .into_iter()
            .collect(),
            ..Default::default()
        };
        let template = TaskTemplate {
            label: "custom".into(),
            command: "node".into(),
            args: vec!["server.js".into()],
            cwd: Some(directory.to_string_lossy().into_owned()),
            before_launch: BeforeLaunch::Custom {
                steps: vec![
                    LaunchStep {
                        command: "npm".into(),
                        args: vec!["run".into(), "build".into()],
                        cwd: Some("$LINELOFT_WORKTREE_ROOT/tools".into()),
                    },
                    LaunchStep {
                        command: "npm".into(),
                        args: vec!["run".into(), "check".into()],
                        cwd: Some("checks".into()),
                    },
                ],
            },
            ..Default::default()
        };
        let run = template.resolve_task("test", &context).unwrap().resolved;
        let prepared = prepare_run(&fs, &root, None, &template, &context, run, cfg!(windows))
            .await
            .unwrap();
        let script = prepared.command.unwrap();
        assert!(script.contains(&root.join("tools").to_string_lossy().to_string()));
        assert!(script.contains(&directory.join("checks").to_string_lossy().to_string()));
        assert!(!script.contains("$LINELOFT_WORKTREE_ROOT"));
        assert_eq!(prepared.cwd, Some(directory));
    }
}
