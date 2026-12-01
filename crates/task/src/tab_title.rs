use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TaskTabKind {
    Java,
    Maven,
    Gradle,
    Node,
    Python,
    Go,
    #[default]
    Command,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TaskTab {
    pub title: Option<String>,
    pub kind: TaskTabKind,
    /// Application module when launch preparation uses a different working directory.
    pub module: Option<PathBuf>,
}

impl TaskTab {
    /// Describe the original command, before launch preparation adds a shell or build steps.
    pub fn suggest(command: &str, args: &[String], directory: Option<&Path>) -> Self {
        let executable = command
            .trim()
            .trim_matches('"')
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("");
        let executable = executable.to_ascii_lowercase();
        let name = [".exe", ".cmd", ".bat", ".ps1"]
            .iter()
            .find_map(|ext| executable.strip_suffix(ext))
            .unwrap_or(&executable);
        let module = || {
            directory.and_then(|path| {
                path.to_str()?
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next()
                    .filter(|part| !part.is_empty() && *part != ".")
                    .map(str::to_owned)
            })
        };
        let (kind, title) = match name {
            "pnpm" | "npm" | "yarn" | "bun" => {
                let script = match args.first().map(String::as_str) {
                    Some("run" | "run-script") => args.get(1).map(String::as_str),
                    Some("dev" | "start" | "test" | "build" | "preview") if name != "npm" => {
                        args.first().map(String::as_str)
                    }
                    _ => None,
                };
                (
                    TaskTabKind::Node,
                    script.map(|script| {
                        if name == "npm" {
                            format!("npm run {script}")
                        } else {
                            format!("{name} {script}")
                        }
                    }),
                )
            }
            "mvn" | "mvnw" | "gradle" | "gradlew" => {
                let maven = matches!(name, "mvn" | "mvnw");
                let tool = if maven { "mvn" } else { "gradle" };
                let mut goals = Vec::new();
                let mut iter = args.iter();
                while let Some(arg) = iter.next() {
                    if matches!(
                        arg.as_str(),
                        "-f" | "--file"
                            | "-s"
                            | "--settings"
                            | "-pl"
                            | "--projects"
                            | "-P"
                            | "--activate-profiles"
                            | "-p"
                            | "--project-dir"
                            | "-b"
                            | "--build-file"
                            | "-gs"
                            | "--global-settings"
                            | "-T"
                            | "--threads"
                            | "-rf"
                            | "--resume-from"
                            | "-x"
                            | "--exclude-task"
                    ) {
                        iter.next();
                    } else if !arg.starts_with('-')
                        && arg
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
                        && !arg.is_empty()
                    {
                        goals.push(arg.as_str());
                    }
                }
                let title = if goals
                    .iter()
                    .any(|goal| matches!(*goal, "spring-boot:run" | "bootRun"))
                {
                    module()
                } else {
                    None
                };
                (
                    if maven {
                        TaskTabKind::Maven
                    } else {
                        TaskTabKind::Gradle
                    },
                    title.or_else(|| {
                        (!goals.is_empty()).then(|| format!("{tool} {}", goals.join(" ")))
                    }),
                )
            }
            "java" => (TaskTabKind::Java, None),
            "node" => (TaskTabKind::Node, None),
            "go" => (
                TaskTabKind::Go,
                args.first()
                    .filter(|arg| matches!(arg.as_str(), "test" | "run" | "build"))
                    .map(|arg| format!("go {arg}")),
            ),
            "python" | "python3" | "uv" | "pytest" => (
                TaskTabKind::Python,
                (name == "pytest" || args.iter().any(|arg| arg == "pytest"))
                    .then(|| "pytest".to_owned()),
            ),
            _ => (TaskTabKind::Command, None),
        };
        Self {
            title,
            kind,
            module: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SpawnInTerminal, TaskContext, TaskTemplate};

    #[test]
    fn tab_title_preserves_task_identity_and_full_command() {
        let saved = TaskTemplate {
            label: "finance-frontend · Dev (CMD)".into(),
            command: "pnpm.cmd".into(),
            args: vec!["run".into(), "dev".into()],
            ..Default::default()
        };
        let original = saved
            .resolve_task("workspace", &TaskContext::default())
            .unwrap();
        assert_eq!(original.resolved.tab.kind, TaskTabKind::Node);
        assert_eq!(original.resolved.tab.title, None);
        let mut edited = saved.clone();
        edited.tab_title = TaskTab::suggest(&saved.command, &saved.args, None).title;
        let resolved = edited
            .resolve_task("workspace", &TaskContext::default())
            .unwrap();
        assert_eq!(original.id, resolved.id);
        assert_eq!(resolved.resolved.full_label, saved.label);
        assert_eq!(resolved.resolved.command_label, "pnpm.cmd run dev");
        assert_eq!(resolved.resolved.tab.title.as_deref(), Some("pnpm dev"));
        let remote = SpawnInTerminal::from_proto(resolved.resolved.to_proto());
        assert_eq!(remote.tab, resolved.resolved.tab);
        assert_eq!(remote.full_label, saved.label);
    }

    #[test]
    fn tab_title_uses_maven_goals_and_application_module() {
        let args = |words: &[&str]| {
            words
                .iter()
                .map(|word| word.to_string())
                .collect::<Vec<_>>()
        };
        let cwd = Some(Path::new("projects/finance-server"));
        assert_eq!(
            TaskTab::suggest(
                "../mvnw.cmd",
                &args(&["-s", "settings.xml", "-pl", "backend", "clean", "deploy"]),
                cwd
            )
            .title
            .as_deref(),
            Some("mvn clean deploy")
        );
        assert_eq!(
            TaskTab::suggest("mvn", &args(&["spring-boot:run"]), cwd)
                .title
                .as_deref(),
            Some("finance-server")
        );
        assert_eq!(
            TaskTab::suggest("gradlew.bat", &args(&["bootRun"]), cwd)
                .title
                .as_deref(),
            Some("finance-server")
        );
        assert_eq!(
            TaskTab::suggest("custom-tool", &args(&["run"]), cwd).title,
            None
        );
    }
}
