use std::{
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

use anyhow::{Context as _, Result, ensure};
use fs::Fs;
use futures::StreamExt as _;
use language::BufferSnapshot;
use regex::Regex;
use task::{
    JavaLaunch, ResolvedTask, SaveStrategy, Shell, SpawnInTerminal, TaskContext, TaskTemplate,
    VariableName,
};

use crate::{TaskSourceKind, development_environment::ResolvedProjectEnvironment};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainClass {
    pub name: String,
    pub source: PathBuf,
    pub spring_boot: bool,
}

/// Older releases of the Java extension use an optional outer class between
/// two dots. Give each runnable tag a label matching its captured class names.
pub fn normalize_test_method_labels(templates: &mut Vec<TaskTemplate>) {
    const LEGACY: &str = "$LINELOFT_CUSTOM_java_class_name.${LINELOFT_CUSTOM_java_outer_class_name:}.$LINELOFT_CUSTOM_java_method_name";
    const METHOD: &str = "java-test-method";
    const NESTED_METHOD: &str = "java-test-method-nested";
    let Some(template) = templates.iter_mut().find(|template| {
        template.label == LEGACY
            && template.tags.len() == 2
            && template.tags.iter().any(|tag| tag == METHOD)
            && template.tags.iter().any(|tag| tag == NESTED_METHOD)
    }) else {
        return;
    };
    let mut nested = template.clone();
    template.label = "$LINELOFT_CUSTOM_java_class_name.$LINELOFT_CUSTOM_java_method_name".into();
    template.tags.retain(|tag| tag == METHOD);
    nested.label =
        "$LINELOFT_CUSTOM_java_outer_class_name.$LINELOFT_CUSTOM_java_class_name.$LINELOFT_CUSTOM_java_method_name"
            .into();
    nested.tags.retain(|tag| tag == NESTED_METHOD);
    templates.push(nested);
}

/// Identifies Java extension tasks that require a matching source declaration.
pub fn is_file_runnable(source: &TaskSourceKind, template: &TaskTemplate) -> bool {
    matches!(source, TaskSourceKind::Language { name } if name.eq_ignore_ascii_case("Java"))
        && template.tags.iter().any(|tag| {
            matches!(
                tag.as_str(),
                "java-main"
                    | "java-test-method"
                    | "java-test-method-nested"
                    | "java-test-class"
                    | "java-test-class-nested"
            )
        })
}

/// Drop obsolete entries for the active file and keep one recent entry per Java target.
/// Generic task IDs also include cursor coordinates, which change when a user revisits a method.
pub(crate) fn reconcile_file_history(
    active_file: &str,
    recent: &mut Vec<(TaskSourceKind, ResolvedTask)>,
    current: &mut Vec<(TaskSourceKind, ResolvedTask)>,
) {
    fn key((source, task): &(TaskSourceKind, ResolvedTask)) -> Option<(String, String, String)> {
        if !is_file_runnable(source, task.original_task()) {
            return None;
        }
        let env = &task.resolved.env;
        Some((
            env.get("LINELOFT_FILE")?.clone(),
            task.resolved_label.clone(),
            env.get("LINELOFT_CUSTOM_java_outer_class_name")
                .cloned()
                .unwrap_or_default(),
        ))
    }

    let valid: collections::HashSet<_> = current.iter().filter_map(key).collect();
    let mut shown = collections::HashSet::default();
    recent.retain(|entry| {
        key(entry).is_none_or(|target| {
            (target.0 != active_file || valid.contains(&target)) && shown.insert(target)
        })
    });
    current.retain(|entry| key(entry).is_none_or(|target| !shown.contains(&target)));
}

/// Use the same runnable query as the gutter. A class name alone is insufficient
/// evidence that a class can be launched or contains tests.
pub(crate) fn file_runnables(
    snapshot: &BufferSnapshot,
    caret: usize,
    templates: &[(TaskSourceKind, TaskTemplate)],
    context: &TaskContext,
) -> Vec<(TaskSourceKind, ResolvedTask)> {
    let mut targets = Vec::new();
    let mut base = context.clone();
    base.task_variables = base
        .task_variables
        .into_iter()
        .filter(|(key, _)| !matches!(key, VariableName::Custom(name) if name.starts_with("java_")))
        .collect();
    for range in snapshot.runnable_ranges(0..snapshot.len()) {
        let mut context = base.clone();
        for (key, value) in &range.extra_captures {
            if key.starts_with("java_") {
                context
                    .task_variables
                    .insert(VariableName::Custom(key.clone().into()), value.clone());
            }
        }
        let class = VariableName::Custom("java_class_name".into());
        if context.task_variables.get(&class).is_none()
            && let Some(stem) = context
                .task_variables
                .get(&VariableName::Stem)
                .map(str::to_owned)
        {
            context.task_variables.insert(class, stem);
        }
        let mut declaration = range.run_range.clone();
        if let Some(layer) = snapshot.syntax_layer_at(range.run_range.start) {
            let mut node = layer
                .node()
                .descendant_for_byte_range(range.run_range.start, range.run_range.end);
            while let Some(current) = node {
                if matches!(
                    current.kind(),
                    "method_declaration" | "constructor_declaration" | "class_declaration"
                ) {
                    declaration = current.byte_range();
                    break;
                }
                node = current.parent();
            }
        }
        let scope = if declaration.contains(&caret) {
            declaration.len()
        } else {
            usize::MAX
        };
        let context = context.into();
        for (kind, template) in templates {
            if !range.runnable.tags.iter().any(|tag| {
                template
                    .tags
                    .iter()
                    .any(|candidate| candidate == tag.0.as_ref())
            }) {
                continue;
            }
            if let Some(task) = template.resolve_in_context(&kind.to_id_base(), &context) {
                targets.push((
                    (scope, range.run_range.start.abs_diff(caret)),
                    kind.clone(),
                    task,
                ));
            }
        }
    }
    targets.sort_by_key(|(rank, _, _)| *rank);
    let mut seen = collections::HashSet::default();
    targets
        .into_iter()
        .filter(|(_, _, task)| seen.insert(task.id.clone()))
        .map(|(_, kind, task)| (kind, task))
        .collect()
}

// Only replace the Java extension's shell-based main runnable. User tasks, including
// user-defined java-main overrides, must retain their own command and shell semantics.
pub fn native_template(source: &TaskSourceKind, mut template: TaskTemplate) -> TaskTemplate {
    if matches!(source, TaskSourceKind::Language { name } if name.eq_ignore_ascii_case("Java"))
        && template.tags.iter().any(|tag| tag == "java-main")
        && template.java.is_none()
    {
        template.command = "java".into();
        template
            .tab_title
            .get_or_insert_with(|| "$LINELOFT_STEM".into());
        template.args.clear();
        template.shell = Shell::System;
        template.literal_args = true;
        template.save = SaveStrategy::All;
        template.cwd = Some("$LINELOFT_WORKTREE_ROOT".into());
        template.java = Some(JavaLaunch {
            source_file: Some("$LINELOFT_FILE".into()),
            ..Default::default()
        });
    }
    template
}

pub async fn read_source(fs: &Arc<dyn Fs>, path: &Path) -> Result<String> {
    let metadata = fs
        .metadata(path)
        .await?
        .with_context(|| format!("File not found: {}", path.display()))?;
    ensure!(
        metadata.len <= 2 * 1024 * 1024,
        "File exceeds the 2 MB inspection limit: {}",
        path.display()
    );
    fs.load(path).await
}

pub async fn main_classes(fs: &Arc<dyn Fs>, module: &Path) -> Result<Vec<MainClass>> {
    let source_root = module.join("src/main/java");
    if !fs.is_dir(&source_root).await {
        return Ok(Vec::new());
    }
    let mut directories = vec![source_root];
    let mut visited = 0;
    let mut candidates = Vec::new();
    while let Some(directory) = directories.pop() {
        let mut entries = fs.read_dir(&directory).await?;
        while let Some(path) = entries.next().await {
            let path = path?;
            visited += 1;
            ensure!(
                visited <= 20_000,
                "Too many source files to inspect. Enter the main class explicitly."
            );
            let Some(metadata) = fs.metadata(&path).await? else {
                continue;
            };
            if metadata.is_symlink {
                continue;
            }
            if metadata.is_dir {
                directories.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "java")
            {
                candidates.extend(parse_main_classes(&read_source(fs, &path).await?, &path));
            }
        }
    }
    candidates.sort_by(|left, right| {
        right
            .spring_boot
            .cmp(&left.spring_boot)
            .then(left.name.cmp(&right.name))
    });
    Ok(candidates)
}

pub fn preferred_main(candidates: &[MainClass]) -> Option<&MainClass> {
    let mut boot = candidates.iter().filter(|candidate| candidate.spring_boot);
    match (boot.next(), boot.next()) {
        (Some(candidate), None) => Some(candidate),
        (None, _) if candidates.len() == 1 => candidates.first(),
        _ => None,
    }
}

pub fn parse_main_classes(text: &str, path: &Path) -> Vec<MainClass> {
    // Mask comments and literals before tokenizing, so documentation and example
    // strings cannot become runnable entry points. Generated classes remain the
    // build tool's responsibility and can be entered explicitly in the form.
    static NON_CODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)/\*.*?\*/|//[^\r\n]*|""".*?"""|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#)
            .expect("valid Java literal pattern")
    });
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{L}_$][\p{L}\p{N}_$]*|[^\s]").expect("valid Java token pattern")
    });
    let code = NON_CODE.replace_all(text, " ");
    let tokens = TOKENS
        .find_iter(&code)
        .map(|token| token.as_str())
        .collect::<Vec<_>>();
    let package = tokens
        .iter()
        .position(|token| *token == "package")
        .map(|index| {
            tokens
                .iter()
                .skip(index + 1)
                .take_while(|token| **token != ";")
                .copied()
                .collect::<String>()
        })
        .unwrap_or_default();
    let mut depth = 0usize;
    let mut name = None;
    let mut spring_boot = false;
    let mut mains = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if depth == 0 && *token == "@" {
            spring_boot |= tokens
                .iter()
                .skip(index + 1)
                .take_while(|token| {
                    **token == "." || token.chars().all(|c| c.is_alphanumeric() || c == '_')
                })
                .take(20)
                .any(|token| *token == "SpringBootApplication");
        }
        if depth == 0 && matches!(*token, "class" | "record" | "enum") {
            name = tokens.get(index + 1).copied();
        }
        if depth == 1 && *token == "main" && tokens.get(index + 1) == Some(&"(") {
            let prefix = tokens[..index]
                .iter()
                .rev()
                .take_while(|token| !matches!(**token, ";" | "{" | "}"))
                .copied()
                .collect::<Vec<_>>();
            let parameters = tokens
                .iter()
                .skip(index + 2)
                .take_while(|token| **token != ")")
                .copied()
                .collect::<Vec<_>>();
            let valid_parameters = parameters.contains(&"String")
                && !parameters.contains(&",")
                && (parameters.windows(2).any(|pair| pair == ["[", "]"])
                    || parameters.windows(3).any(|pair| pair == [".", ".", "."]));
            if prefix.contains(&"public")
                && prefix.contains(&"static")
                && prefix.first() == Some(&"void")
                && valid_parameters
            {
                if let Some(name) = name {
                    mains.push(MainClass {
                        name: if package.is_empty() {
                            name.to_owned()
                        } else {
                            format!("{package}.{name}")
                        },
                        source: path.to_owned(),
                        spring_boot,
                    });
                }
            }
        }
        match *token {
            "{" => depth += 1,
            "}" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    name = None;
                    spring_boot = false;
                }
            }
            _ => {}
        }
    }
    mains
}

pub async fn nearest_module(fs: &Arc<dyn Fs>, file: &Path, root: &Path) -> Result<PathBuf> {
    for directory in file
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .take_while(|directory| directory.starts_with(root))
    {
        if fs.is_file(&directory.join("pom.xml")).await
            || fs.is_file(&directory.join("build.gradle")).await
            || fs.is_file(&directory.join("build.gradle.kts")).await
        {
            return Ok(directory.to_owned());
        }
    }
    Ok(root.to_owned())
}

fn resolved(value: &Option<String>, context: &TaskContext) -> Result<Option<String>> {
    value
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            task::substitute_variables_in_str(value, context)
                .context("The Java launch target contains an unresolved variable")
        })
        .transpose()
}

pub async fn configure_run(
    fs: &Arc<dyn Fs>,
    root: &Path,
    environment: Option<&ResolvedProjectEnvironment>,
    template: &TaskTemplate,
    context: &TaskContext,
    run: &mut SpawnInTerminal,
    is_windows: bool,
) -> Result<bool> {
    let Some(java) = &template.java else {
        return Ok(false);
    };
    let source = resolved(&java.source_file, context)?.map(|file| root.join(file));
    let module = if let Some(module) = resolved(&java.module, context)? {
        root.join(module)
    } else if let Some(source) = &source {
        nearest_module(fs, source, root).await?
    } else {
        run.cwd.clone().unwrap_or_else(|| root.to_owned())
    };
    let module = util::paths::normalize_path(&module);
    ensure!(
        fs.is_dir(&module).await,
        "Application module does not exist: {}. Choose an application module in Run Configuration.",
        module.display()
    );
    let mut main = resolved(&java.main_class, context)?;
    if main.is_none()
        && let Some(source) = &source
    {
        let candidates = parse_main_classes(&read_source(fs, source).await?, source);
        let class = run.env.get("LINELOFT_CUSTOM_java_class_name");
        main = if let Some(class) = class {
            candidates
                .iter()
                .find(|candidate| candidate.name.rsplit('.').next() == Some(class.as_str()))
        } else {
            preferred_main(&candidates)
        }
        .map(|candidate| candidate.name.clone());
    }
    let spring_boot = template.args.iter().any(|arg| arg == "spring-boot:run");
    if main.is_none() && source.is_none() {
        let candidates = main_classes(fs, &module).await?;
        main = preferred_main(&candidates).map(|candidate| candidate.name.clone());
        ensure!(
            main.is_some() || candidates.len() <= 1,
            "Several Java entry points were found in {}. Choose the main class in Run Configuration instead of relying on Maven's class ordering.",
            module.display()
        );
    }
    if let Some(main) = &main {
        ensure!(
            main.split('.').all(|part| !part.is_empty()
                && part.chars().enumerate().all(|(index, c)| c.is_alphabetic()
                    || matches!(c, '_' | '$')
                    || (index > 0 && c.is_ascii_digit()))),
            "Enter a fully qualified Java main class, such as com.example.Application."
        );
    }
    run.tab.module = Some(module.clone());
    if template.tab_title.as_deref() == Some("$LINELOFT_STEM")
        && template.tags.iter().any(|tag| tag == "java-main")
        && let Some(name) = main.as_deref().and_then(|class| class.rsplit('.').next())
    {
        run.tab.title = Some(name.to_owned());
    }
    if fs.is_file(&module.join("pom.xml")).await {
        if spring_boot {
            ensure!(
                !run.args
                    .iter()
                    .any(|arg| matches!(arg.as_str(), "-pl" | "--projects")
                        || arg.starts_with("--projects=")),
                "Remove the Maven reactor selection from arguments; choose the application module in the form instead."
            );
            remove_file_argument(&mut run.args);
            let path = module.join("pom.xml");
            let file = if run.literal_args {
                path.to_string_lossy().into_owned()
            } else {
                crate::development_environment::quote_path_for_task(&path, &run.shell, false)?
            };
            run.args.extend(["-f".into(), file]);
            if let Some(main) = main {
                run.args
                    .retain(|arg| !arg.starts_with("-Dspring-boot.run.main-class="));
                run.args.push(crate::launch_preparation::run_argument(
                    run,
                    &format!("-Dspring-boot.run.main-class={main}"),
                )?);
            }
            if let Some(cwd) = &run.cwd
                && !run
                    .args
                    .iter()
                    .any(|arg| arg.starts_with("-Dspring-boot.run.workingDirectory="))
            {
                run.args.push(crate::launch_preparation::run_argument(
                    run,
                    &format!("-Dspring-boot.run.workingDirectory={}", cwd.display()),
                )?);
            }
        } else {
            let main = main.context(
                "No unique Java main class was found. Choose a main class in Run Configuration.",
            )?;
            let program_arguments = std::mem::take(&mut run.args);
            let java = run.command.take().unwrap_or_else(|| "java".into());
            run.command = Some(maven_command(fs, &module, root, environment, is_windows).await?);
            run.shell = Shell::System;
            run.literal_args = true;
            let arguments = std::iter::once(format!("-classpath %classpath {main}"))
                .chain(program_arguments.iter().map(|argument| {
                    let argument = if is_windows {
                        util::shell::ShellKind::quote_windows_argument(argument)
                    } else {
                        argument.as_str().into()
                    };
                    // Plexus parses exec.args before Commons Exec invokes Java. Windows
                    // needs CRT quoting inside that parser's quoting, not shell escaping.
                    format!("'{}'", argument.replace('\'', "'\"'\"'"))
                }))
                .collect::<Vec<_>>()
                .join(" ");
            let arguments_property = if program_arguments.is_empty() {
                format!("-Dexec.args={arguments}")
            } else {
                // Keep arbitrary program arguments out of mvn.cmd's second round of
                // command-line parsing. Maven resolves this environment property itself.
                "-Dexec.args=${env.LINELOFT_JAVA_ARGUMENTS}".into()
            };
            run.args = vec![
                "-f".into(),
                module.join("pom.xml").to_string_lossy().into_owned(),
                "exec:exec".into(),
                format!("-Dexec.executable={java}"),
                arguments_property,
                if source
                    .as_ref()
                    .is_some_and(|source| source.starts_with(module.join("src/test/java")))
                {
                    "-Dexec.classpathScope=test"
                } else {
                    "-Dexec.classpathScope=runtime"
                }
                .into(),
                "-Dexec.longClasspath=true".into(),
                "-Dexec.inheritIo=true".into(),
            ];
            if let Some(cwd) = &run.cwd {
                run.args
                    .push(format!("-Dexec.workingdir={}", cwd.display()));
            }
            if let Some(environment) = environment {
                environment.apply_run(run, &template.env)?;
            }
            if !program_arguments.is_empty() {
                run.env.insert("LINELOFT_JAVA_ARGUMENTS".into(), arguments);
            }
        }
        return Ok(true);
    }
    ensure!(
        !spring_boot,
        "No pom.xml in the selected application module: {}",
        module.display()
    );
    if fs.is_file(&module.join("build.gradle")).await
        || fs.is_file(&module.join("build.gradle.kts")).await
    {
        anyhow::bail!(
            "This Java entry point belongs to Gradle. Use the discovered Gradle Run / Spring Boot Run configuration, or configure a JavaExec task for the selected main class."
        );
    }
    let source = source.context("Select a Maven module or a Java source file to run.")?;
    // Java's source-file launcher provides a portable fallback for standalone files.
    // It is intentionally not used for build-tool projects with dependency classpaths.
    run.args.insert(0, source.to_string_lossy().into_owned());
    run.literal_args = true;
    run.shell = Shell::System;
    Ok(false)
}

pub(crate) fn remove_file_argument(args: &mut Vec<String>) {
    let mut skip = false;
    args.retain(|arg| {
        if skip {
            skip = false;
            return false;
        }
        if matches!(arg.as_str(), "-f" | "--file") {
            skip = true;
            return false;
        }
        !arg.starts_with("--file=")
    });
}

async fn maven_command(
    fs: &Arc<dyn Fs>,
    module: &Path,
    root: &Path,
    environment: Option<&ResolvedProjectEnvironment>,
    is_windows: bool,
) -> Result<String> {
    if environment.is_none_or(|environment| environment.settings.prefer_wrapper != Some(false)) {
        let wrapper = if is_windows { "mvnw.cmd" } else { "mvnw" };
        for directory in module
            .ancestors()
            .take_while(|directory| directory.starts_with(root))
        {
            let path = directory.join(wrapper);
            if fs.is_file(&path).await {
                return Ok(path.to_string_lossy().into_owned());
            }
        }
    }
    Ok("mvn".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use task::{BeforeLaunch, TaskVariables, VariableName};

    #[test]
    fn entry_points_ignore_examples_nested_classes_and_non_main_methods() {
        let classes = parse_main_classes(
            r#"
            package sample;
            // class Fake { public static void main(String[] args) {} }
            @SpringBootApplication
            public class Application {
                String example = "public static void main(String[] args) {}";
                class Nested { public static void main(String[] args) {} }
                public static void main(String[] args) {}
            }
            class Utility { public static void main(String... args) {} }
            class Invalid { public void main(String[] args) {} }
        "#,
            Path::new("Application.java"),
        );
        assert_eq!(
            classes
                .iter()
                .map(|class| class.name.as_str())
                .collect::<Vec<_>>(),
            ["sample.Application", "sample.Utility"]
        );
        assert_eq!(preferred_main(&classes).unwrap().name, "sample.Application");
        let mut ambiguous = classes.clone();
        ambiguous[1].spring_boot = true;
        assert!(preferred_main(&ambiguous).is_none());
    }

    #[test]
    fn native_java_tasks_do_not_override_user_commands() {
        let template = TaskTemplate {
            label: "Run main".into(),
            command: "legacy script".into(),
            tags: vec!["java-main".into()],
            shell: Shell::Program("/bin/sh".into()),
            ..Default::default()
        };
        assert_eq!(
            native_template(&TaskSourceKind::UserInput, template.clone()),
            template
        );
        let native = native_template(
            &TaskSourceKind::Language {
                name: "Java".into(),
            },
            template,
        );
        assert_eq!(native.command, "java");
        assert_eq!(native.shell, Shell::System);
        assert!(native.literal_args);
        assert_eq!(
            native.java.unwrap().source_file.as_deref(),
            Some("$LINELOFT_FILE")
        );
    }

    #[gpui::test]
    #[ignore = "Requires LINELOFT_JAVA_EXTENSION_DIR pointing to the installed Java extension"]
    fn run_picker_uses_installed_java_gutter_queries(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        let extension = PathBuf::from(std::env::var_os("LINELOFT_JAVA_EXTENSION_DIR").unwrap());
        let assets = extension.join("languages/java");
        let wasm = std::fs::read(extension.join("grammars/java.wasm")).unwrap();
        let grammar = language::with_parser(|parser| {
            let mut store = parser.take_wasm_store().unwrap();
            let grammar = store.load_language("java", &wasm);
            parser.set_wasm_store(store).unwrap();
            grammar.unwrap()
        });
        let query = std::fs::read_to_string(assets.join("runnables.scm")).unwrap();
        let language = Arc::new(
            language::Language::new(
                language::LanguageConfig {
                    name: "Java".into(),
                    ..Default::default()
                },
                Some(grammar),
            )
            .with_runnable_query(&query)
            .unwrap(),
        );
        let source = TaskSourceKind::Language {
            name: "Java".into(),
        };
        let mut templates: Vec<TaskTemplate> =
            serde_json::from_slice(&std::fs::read(assets.join("tasks.json")).unwrap()).unwrap();
        normalize_test_method_labels(&mut templates);
        let templates: Vec<_> = templates
            .into_iter()
            .filter(|t| is_file_runnable(&source, t))
            .map(|t| (source.clone(), native_template(&source, t)))
            .collect();
        let mut check = |code: &str, cursor: &str, class: &str| {
            let buffer = cx.new(|cx| {
                language::Buffer::local(code.to_owned(), cx).with_language(language.clone(), cx)
            });
            cx.executor().run_until_parked();
            let context = TaskContext {
                task_variables: TaskVariables::from_iter([
                    (VariableName::WorktreeRoot, "/sample".into()),
                    (VariableName::File, format!("/sample/{class}.java")),
                    (VariableName::Stem, class.to_owned()),
                    (VariableName::Column, code.find(cursor).unwrap().to_string()),
                ]),
                ..Default::default()
            };
            buffer.update(cx, |buffer, _| {
                file_runnables(
                    &buffer.snapshot(),
                    code.find(cursor).unwrap(),
                    &templates,
                    &context,
                )
            })
        };
        let main =
            "package demo; class Main { public static void main(String[] args) { greet(); } }";
        let tasks = check(main, "greet", "Main");
        assert_eq!(
            tasks
                .iter()
                .map(|(_, t)| t.resolved_label.as_str())
                .collect::<Vec<_>>(),
            ["Run Main"]
        );
        assert!(
            check(
                "class MainTest { /* @Test */ void read() {} }",
                "read",
                "MainTest"
            )
            .is_empty()
        );
        let mixed = "class Mixed { public static void main(String[] args) { greet(); } @Test void testLogin() { assertTrue(true); } }";
        let tasks = check(mixed, "assertTrue", "Mixed");
        assert_eq!(tasks[0].1.resolved_label, "Mixed.testLogin");
        let nested =
            "class Outer { @Nested class Inner { @Test void verify() { assertTrue(true); } } }";
        assert_eq!(
            check(nested, "assertTrue", "Outer")[0].1.resolved_label,
            "Outer.Inner.verify"
        );
        assert!(
            tasks[0]
                .1
                .original_task()
                .tags
                .iter()
                .any(|t| t == "java-test-method")
        );
        assert!(
            tasks
                .iter()
                .any(|(_, task)| task.resolved_label == "Test class Mixed")
        );
        assert_eq!(
            check(mixed, "greet", "Mixed")[0].1.resolved_label,
            "Run Mixed"
        );
        let mut recent = tasks;
        recent.extend(check(mixed, "greet", "Mixed"));
        recent.extend(check(main, "greet", "Main"));
        let mut current = check(&main.replace("class Main", "class Mixed"), "main", "Mixed");
        reconcile_file_history("/sample/Mixed.java", &mut recent, &mut current);
        assert_eq!(
            recent
                .iter()
                .map(|(_, t)| t.resolved_label.as_str())
                .collect::<Vec<_>>(),
            ["Run Mixed", "Run Main"]
        );
        assert!(current.is_empty());
    }

    #[gpui::test]
    async fn module_and_entry_point_are_independent_from_working_directory(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/java project"));
        fs.insert_tree(&root, serde_json::json!({
            "pom.xml": "<project><packaging>pom</packaging><modules><module>app</module><module>common</module></modules></project>",
            "app": {"pom.xml": "<project/>", "src":{"main":{"java":{"sample":{"Main.java": "package sample; public class Main { public static void main(String[] args) {} }"}}}}},
            "common": {"pom.xml": "<project/>"}
        })).await;
        let fs: Arc<dyn Fs> = fs;
        let template = TaskTemplate {
            label: "Spring app".into(),
            command: "mvn".into(),
            args: vec!["spring-boot:run".into()],
            literal_args: true,
            cwd: Some(root.to_string_lossy().into_owned()),
            java: Some(JavaLaunch {
                module: Some("app".into()),
                main_class: Some("sample.Main".into()),
                source_file: None,
            }),
            ..Default::default()
        };
        let context = TaskContext::default();
        let run = template.resolve_task("test", &context).unwrap().resolved;
        let prepared = crate::launch_preparation::prepare_run(
            &fs,
            &root,
            None,
            &template,
            &context,
            run.clone(),
            true,
        )
        .await
        .unwrap();
        assert!(prepared.command_label.contains("-pl app -am"));
        let launch = prepared.command_label.lines().last().unwrap();
        assert!(launch.contains(root.join("app").join("pom.xml").to_str().unwrap()));
        assert!(launch.contains("-Dspring-boot.run.main-class=sample.Main"));
        assert!(launch.contains(&format!(
            "-Dspring-boot.run.workingDirectory={}",
            root.display()
        )));
        assert_eq!(prepared.cwd, Some(root.clone()));
        assert_eq!(prepared.id, run.id);
        let invalid = TaskTemplate {
            java: None,
            before_launch: BeforeLaunch::Disabled,
            ..template
        };
        let run = invalid.resolve_task("invalid", &context).unwrap().resolved;
        let error =
            crate::launch_preparation::prepare_run(&fs, &root, None, &invalid, &context, run, true)
                .await
                .unwrap_err();
        assert!(error.to_string().contains("aggregator POM"));
    }

    #[gpui::test]
    async fn gutter_run_builds_the_selected_class_with_a_native_shell(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.executor());
        let root = PathBuf::from(util::path!("/gutter project"));
        let file = root.join("app/src/main/java/sample/Tool.java");
        fs.insert_tree(&root, serde_json::json!({
            "pom.xml": "<project><packaging>pom</packaging><modules><module>app</module></modules></project>",
            "app": {"pom.xml": "<project/>", "src":{"main":{"java":{"sample":{"Tool.java": "package sample; public class Tool { public static void main(String[] args) {} }"}}}}}
        })).await;
        let fs: Arc<dyn Fs> = fs;
        let template = native_template(
            &TaskSourceKind::Language {
                name: "Java".into(),
            },
            TaskTemplate {
                label: "Run Tool".into(),
                command: "POSIX SCRIPT".into(),
                tags: vec!["java-main".into()],
                ..Default::default()
            },
        );
        let context = TaskContext {
            cwd: Some(root.clone()),
            task_variables: TaskVariables::from_iter([
                (VariableName::File, file.to_string_lossy().into_owned()),
                (
                    VariableName::WorktreeRoot,
                    root.to_string_lossy().into_owned(),
                ),
                (
                    VariableName::Custom("java_class_name".into()),
                    "Tool".into(),
                ),
            ]),
            ..Default::default()
        };
        let run = template.resolve_task("gutter", &context).unwrap().resolved;
        let prepared = crate::launch_preparation::prepare_run(
            &fs, &root, None, &template, &context, run, true,
        )
        .await
        .unwrap();
        assert!(prepared.command_label.contains("install"));
        assert!(prepared.command_label.contains("exec:exec"));
        assert!(prepared.command_label.contains("%classpath sample.Tool"));
        assert_eq!(prepared.tab.title.as_deref(), Some("Tool"));
        assert_eq!(
            prepared.tab.module.as_deref(),
            Some(root.join("app").as_path())
        );
        assert_eq!(prepared.tab.kind, task::TaskTabKind::Java);
        assert!(!prepared.command.as_ref().unwrap().contains("/bin/sh"));
        assert!(!prepared.command_label.contains("clean"));
        assert!(matches!(prepared.shell, Shell::WithArguments { .. }));
    }

    #[cfg(windows)]
    #[gpui::test]
    #[ignore = "Requires an explicitly provisioned local Maven fixture and JDK"]
    async fn run_provisioned_maven_fixture(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let root = PathBuf::from(std::env::var("LINELOFT_JAVA_FIXTURE").expect("fixture path"));
        let config: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("qa.json")).unwrap()).unwrap();
        let fs: Arc<dyn Fs> = fs::RealFs::new(None, cx.executor());
        let environment = ResolvedProjectEnvironment::new(
            serde_json::from_value(config["environment"].clone()).unwrap(),
            &root,
        );
        for entry in config["tasks"].as_array().unwrap() {
            let template: TaskTemplate = serde_json::from_value(entry.clone()).unwrap();
            let context = TaskContext {
                cwd: Some(root.clone()),
                ..Default::default()
            };
            let mut run = template.resolve_task("qa", &context).unwrap().resolved;
            environment.apply_run(&mut run, &template.env).unwrap();
            let prepared = crate::launch_preparation::prepare_run(
                &fs,
                &root,
                Some(&environment),
                &template,
                &context,
                run,
                true,
            )
            .await
            .unwrap();
            let (program, args) = task::ShellBuilder::new(&prepared.shell, true)
                .non_interactive()
                .build_no_quote(prepared.command.clone(), &prepared.args);
            let output = std::process::Command::new(program)
                .args(args)
                .current_dir(&root)
                .envs(&prepared.env)
                .output()
                .unwrap();
            let output_text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            std::fs::write(root.join(format!("{}.log", template.label)), &output_text).unwrap();
            assert!(output.status.success(), "{}: {output_text}", template.label);
            assert!(output_text.contains("LINELOFT_REACTOR_RUN_OK"));
            assert!(output_text.contains("LINELOFT_CWD_OK"));
        }
    }
}
