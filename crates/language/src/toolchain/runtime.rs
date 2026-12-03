use super::*;
use crate::ManifestName;
use anyhow::{Context as _, Result, anyhow, ensure};
use std::{path::Path, time::Duration};
use util::command::new_command;

#[derive(Clone, Copy)]
enum RuntimeKind {
    Node,
    Java,
    Go,
}

pub struct RuntimeToolchainLister {
    language: LanguageName,
    kind: RuntimeKind,
}

impl RuntimeToolchainLister {
    pub fn for_language(language: LanguageName) -> Option<Arc<dyn ToolchainLister>> {
        let kind = match language.as_ref() {
            "JavaScript" | "TypeScript" | "TSX" | "Vue.js" | "Vue" => RuntimeKind::Node,
            "Java" => RuntimeKind::Java,
            "Go" => RuntimeKind::Go,
            _ => return None,
        };
        Some(Arc::new(Self { language, kind }))
    }

    fn executable(&self) -> &'static str {
        match (self.kind, cfg!(windows)) {
            (RuntimeKind::Node, true) => "node.exe",
            (RuntimeKind::Node, false) => "node",
            (RuntimeKind::Java, true) => "java.exe",
            (RuntimeKind::Java, false) => "java",
            (RuntimeKind::Go, true) => "go.exe",
            (RuntimeKind::Go, false) => "go",
        }
    }

    async fn executable_path(&self, path: PathBuf) -> Result<PathBuf> {
        let path = if smol::fs::metadata(&path).await?.is_dir() {
            let direct = path.join(self.executable());
            if smol::fs::metadata(&direct).await.is_ok() {
                direct
            } else {
                path.join("bin").join(self.executable())
            }
        } else {
            path
        };
        let path = smol::fs::canonicalize(path).await?;
        ensure!(
            path.is_file(),
            "Choose an installed runtime executable or its directory"
        );
        Ok(util::paths::SanitizedPath::new(&path).to_path_buf())
    }
}

#[async_trait]
impl ToolchainLister for RuntimeToolchainLister {
    async fn list(
        &self,
        _worktree_root: PathBuf,
        _subroot_relative_path: Arc<RelPath>,
        project_env: Option<HashMap<String, String>>,
    ) -> ToolchainList {
        let environment = project_env.unwrap_or_else(|| std::env::vars().collect());
        let mut candidates = Vec::new();
        if matches!(self.kind, RuntimeKind::Java) {
            if let Some(home) = environment.get("JAVA_HOME") {
                candidates.push(PathBuf::from(home).join("bin").join(self.executable()));
            }
        }
        if matches!(self.kind, RuntimeKind::Go) {
            if let Some(root) = environment.get("GOROOT") {
                candidates.push(PathBuf::from(root).join("bin").join(self.executable()));
            }
        }
        if let Some((_, path)) = environment
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
        {
            candidates.extend(
                std::env::split_paths(path)
                    .filter(|path| path.is_absolute())
                    .map(|path| path.join(self.executable())),
            );
        }
        let mut visited = std::collections::HashSet::new();
        let mut toolchains = Vec::new();
        for path in candidates {
            let Ok(path) = smol::fs::canonicalize(path).await else {
                continue;
            };
            if visited.insert(path.clone()) {
                match self.resolve(path, Some(environment.clone())).await {
                    Ok(toolchain) => {
                        if !toolchains
                            .iter()
                            .any(|existing: &Toolchain| existing.path == toolchain.path)
                        {
                            toolchains.push(toolchain);
                        }
                    }
                    Err(error) => log::debug!("Cannot inspect installed runtime: {error:#}"),
                }
            }
        }
        ToolchainList {
            toolchains,
            default: None,
            groups: Default::default(),
        }
    }

    async fn resolve(
        &self,
        path: PathBuf,
        environment: Option<HashMap<String, String>>,
    ) -> Result<Toolchain> {
        let path = self
            .executable_path(path)
            .await
            .context("Cannot find runtime executable")?;
        let mut command = new_command(&path);
        match self.kind {
            RuntimeKind::Java => command.args(["-XshowSettings:properties", "-version"]),
            RuntimeKind::Node => command.arg("--version"),
            RuntimeKind::Go => command.args(["env", "-json", "GOROOT", "GOVERSION"]),
        };
        command.kill_on_drop(true);
        if let Some(environment) = environment {
            command.envs(environment);
        }
        if matches!(self.kind, RuntimeKind::Go) {
            command.env("GOTOOLCHAIN", "local");
        }
        let output = futures_lite::future::race(
            async { command.output().await.map_err(anyhow::Error::from) },
            async {
                smol::Timer::after(Duration::from_secs(3)).await;
                Err(anyhow!("Runtime version check timed out"))
            },
        )
        .await?;
        ensure!(
            output.status.success(),
            "Runtime version check failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let output = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let version = runtime_version(&output, self.kind)?;
        let (path, bin, home) = match self.kind {
            RuntimeKind::Node => {
                let bin = path
                    .parent()
                    .context("Runtime executable has no parent directory")?
                    .to_path_buf();
                let home = bin
                    .parent()
                    .context("Runtime executable has no installation directory")?
                    .to_path_buf();
                (path, bin, home)
            }
            RuntimeKind::Java => {
                // System launchers (notably /usr/bin/java on macOS) live outside the JDK.
                let reported_home = java_home(&output)?;
                let mut home = smol::fs::canonicalize(reported_home).await?;
                let compiler = if cfg!(windows) { "javac.exe" } else { "javac" };
                // Java 8 reports its bundled JRE as java.home, even when invoked from a JDK.
                if home.file_name().is_some_and(|name| name == "jre") {
                    if let Some(parent) = home.parent() {
                        if smol::fs::metadata(parent.join("bin").join(compiler))
                            .await
                            .is_ok_and(|metadata| metadata.is_file())
                        {
                            home = parent.to_path_buf();
                        }
                    }
                }
                let home = util::paths::SanitizedPath::new(&home).to_path_buf();
                let bin = home.join("bin");
                ensure!(
                    smol::fs::metadata(bin.join(compiler))
                        .await
                        .is_ok_and(|metadata| metadata.is_file()),
                    "Choose a JDK containing both java and javac"
                );
                let path = self.executable_path(bin.clone()).await?;
                (path, bin, home)
            }
            RuntimeKind::Go => {
                let values: serde_json::Value = serde_json::from_str(output.trim())?;
                let home = PathBuf::from(
                    values["GOROOT"]
                        .as_str()
                        .context("Go did not report GOROOT")?,
                );
                ensure!(home.is_absolute(), "Go reported a relative GOROOT");
                let bin = home.join("bin");
                (path, bin, home)
            }
        };
        let (label, kind) = match self.kind {
            RuntimeKind::Node => ("Node.js", "node"),
            RuntimeKind::Java => ("Java", "java"),
            RuntimeKind::Go => ("Go", "go"),
        };
        Ok(Toolchain {
            name: format!("{label} {version}").into(),
            path: path.to_string_lossy().into_owned().into(),
            language_name: self.language.clone(),
            as_json: serde_json::json!({ "lineloft_runtime": kind, "version": version, "bin": bin, "home": home }),
        })
    }

    fn activation_script(
        &self,
        _toolchain: &Toolchain,
        _shell: ShellKind,
        _cx: &App,
    ) -> BoxFuture<'static, Vec<String>> {
        // Runtime paths are passed as process environment values, not interpolated into shell commands.
        Box::pin(async { Vec::new() })
    }

    fn meta(&self) -> ToolchainMetadata {
        match self.kind {
            RuntimeKind::Node => ToolchainMetadata {
                term: "Node.js Interpreter".into(),
                new_toolchain_placeholder: "Path to Node.js executable or installation directory"
                    .into(),
                manifest_name: ManifestName::from(gpui::SharedString::new_static("package.json")),
            },
            RuntimeKind::Java => ToolchainMetadata {
                term: "Java JDK".into(),
                new_toolchain_placeholder: "Path to Java executable or JDK home directory".into(),
                manifest_name: ManifestName::from(gpui::SharedString::new_static("pom.xml")),
            },
            RuntimeKind::Go => ToolchainMetadata {
                term: "Go SDK".into(),
                new_toolchain_placeholder: "Path to Go executable or installation directory".into(),
                manifest_name: ManifestName::from(gpui::SharedString::new_static("go.mod")),
            },
        }
    }
}

fn runtime_version(output: &str, kind: RuntimeKind) -> Result<String> {
    if matches!(kind, RuntimeKind::Go) {
        let values: serde_json::Value = serde_json::from_str(output.trim())?;
        return values["GOVERSION"]
            .as_str()
            .and_then(|version| version.strip_prefix("go"))
            .filter(|version| version.starts_with(|character: char| character.is_ascii_digit()))
            .map(str::to_owned)
            .context("Go did not report a recognized version");
    }
    let mut lines = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let version = match kind {
        RuntimeKind::Node => {
            lines
                .next()
                .and_then(|line| line.strip_prefix('v'))
                .filter(|version| {
                    version
                        .chars()
                        .next()
                        .is_some_and(|character| character.is_ascii_digit())
                })
        }
        RuntimeKind::Java => lines.find_map(|line| {
            (line.starts_with("java version ") || line.starts_with("openjdk version "))
                .then(|| line.split('"').nth(1))
                .flatten()
        }),
        RuntimeKind::Go => None,
    };
    version
        .filter(|version| !version.is_empty())
        .map(str::to_owned)
        .context("Executable did not report a recognized runtime version")
}

fn java_home(output: &str) -> Result<PathBuf> {
    let home = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("java.home = "))
        .map(str::trim)
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .context("Java did not report its installation directory")?;
    ensure!(
        home.is_absolute(),
        "Java reported a relative installation directory"
    );
    Ok(home)
}

pub fn apply_java_project_runtime(toolchain: &Toolchain, configuration: &mut serde_json::Value) {
    if toolchain
        .as_json
        .get("lineloft_runtime")
        .and_then(|value| value.as_str())
        != Some("java")
        || configuration
            .pointer("/java/configuration/runtimes")
            .is_some()
        || configuration.get("java.configuration.runtimes").is_some()
    {
        return;
    }
    let Some(home) = toolchain
        .as_json
        .get("home")
        .and_then(|value| value.as_str())
    else {
        return;
    };
    let Some(version) = toolchain
        .as_json
        .get("version")
        .and_then(|value| value.as_str())
    else {
        return;
    };
    let version = version.strip_prefix("1.").unwrap_or(version);
    let Some(major) = version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
    else {
        return;
    };
    if major < 8 || !Path::new(home).is_absolute() {
        return;
    }
    // JDTLS can require a newer service JDK than the project. Do not change its launcher JAVA_HOME.
    let name = if major == 8 {
        "JavaSE-1.8".to_owned()
    } else {
        format!("JavaSE-{major}")
    };
    let mut defaults = serde_json::json!({"java": {"configuration": {"runtimes": [
        {"name": name, "path": home, "default": true}
    ]}}});
    util::merge_json_value_into(configuration.clone(), &mut defaults);
    *configuration = defaults;
}

pub fn apply_runtime_environment(
    toolchain: &Toolchain,
    environment: &mut HashMap<String, String>,
    windows: bool,
) {
    let Some(kind @ ("node" | "java" | "go")) = toolchain
        .as_json
        .get("lineloft_runtime")
        .and_then(|value| value.as_str())
    else {
        return;
    };
    let Some(bin) = toolchain
        .as_json
        .get("bin")
        .and_then(|value| value.as_str())
    else {
        return;
    };
    let path_key = environment
        .keys()
        .find(|key| {
            if windows {
                key.eq_ignore_ascii_case("PATH")
            } else {
                key.as_str() == "PATH"
            }
        })
        .cloned()
        .unwrap_or_else(|| "PATH".into());
    let separator = if windows { ';' } else { ':' };
    let current = environment.get(&path_key).cloned().unwrap_or_default();
    environment.insert(
        path_key,
        if current.is_empty() {
            bin.into()
        } else {
            format!("{bin}{separator}{current}")
        },
    );
    if kind == "java" {
        if let Some(home) = toolchain
            .as_json
            .get("home")
            .and_then(|value| value.as_str())
        {
            environment.insert("JAVA_HOME".into(), home.into());
        }
    }
    if kind == "go" {
        if let Some(home) = toolchain
            .as_json
            .get("home")
            .and_then(|value| value.as_str())
        {
            environment.insert("GOROOT".into(), home.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_jdk_preserves_explicit_runtimes_and_service_configuration() {
        let home = if cfg!(windows) {
            "C:\\JDK 17"
        } else {
            "/opt/JDK 17"
        };
        let toolchain = Toolchain {
            name: "Java 17".into(),
            path: "java".into(),
            language_name: "Java".into(),
            as_json: serde_json::json!({"lineloft_runtime":"java", "version":"17.0.12", "home":home}),
        };
        let mut config =
            serde_json::json!({"java_home":"service-jdk", "java":{"format":{"enabled":false}}});
        apply_java_project_runtime(&toolchain, &mut config);
        assert_eq!(config["java_home"], "service-jdk");
        assert_eq!(
            config["java"]["configuration"]["runtimes"][0]["name"],
            "JavaSE-17"
        );
        assert_eq!(config["java"]["format"]["enabled"], false);
        config["java"]["configuration"]["runtimes"] = serde_json::json!([]);
        let explicit = config.clone();
        apply_java_project_runtime(&toolchain, &mut config);
        assert_eq!(config, explicit);
    }

    #[test]
    fn accepts_runtime_versions_and_rejects_arbitrary_output() {
        assert_eq!(
            runtime_version(
                r#"{"GOVERSION":"go1.25.0","GOROOT":"/opt/go"}"#,
                RuntimeKind::Go
            )
            .unwrap(),
            "1.25.0"
        );
        assert!(runtime_version(r#"{"GOVERSION":"devel"}"#, RuntimeKind::Go).is_err());
        assert_eq!(
            runtime_version("v24.16.0\n", RuntimeKind::Node).unwrap(),
            "24.16.0"
        );
        assert_eq!(
            runtime_version("openjdk version \"21.0.4\" 2024-07-16\n", RuntimeKind::Java).unwrap(),
            "21.0.4"
        );
        assert!(runtime_version("not a runtime", RuntimeKind::Node).is_err());
        assert!(runtime_version("unknown", RuntimeKind::Java).is_err());
    }

    #[test]
    fn runtime_environment_preserves_path_casing_and_literal_characters() {
        let toolchain = Toolchain {
            name: "Java 21".into(),
            path: "C:\\SDK & tools\\bin\\java.exe".into(),
            language_name: "Java".into(),
            as_json: serde_json::json!({"lineloft_runtime": "java", "bin": "C:\\SDK & tools\\bin", "home": "C:\\SDK & tools"}),
        };
        let mut environment = HashMap::from_iter([("Path".into(), "C:\\Windows".into())]);
        apply_runtime_environment(&toolchain, &mut environment, true);
        assert_eq!(environment["Path"], "C:\\SDK & tools\\bin;C:\\Windows");
        assert_eq!(environment["JAVA_HOME"], "C:\\SDK & tools");
        assert!(!environment.contains_key("PATH"));
    }

    #[test]
    fn java_properties_identify_the_runtime_behind_a_system_launcher() {
        let home = if cfg!(windows) {
            "C:\\SDK & tools\\jdk-21"
        } else {
            "/Library/Java/JavaVirtualMachines/jdk-21.jdk/Contents/Home"
        };
        let output = format!(
            "Property settings:\n    java.home = {home}\n    java.version = 21.0.4\n\nopenjdk version \"21.0.4\" 2024-07-16\n"
        );
        assert_eq!(java_home(&output).unwrap(), PathBuf::from(home));
        assert_eq!(
            runtime_version(&output, RuntimeKind::Java).unwrap(),
            "21.0.4"
        );
        assert!(java_home("java.home = relative/path").is_err());
        assert!(java_home("java.home = ").is_err());
        assert!(
            runtime_version("java.vendor = \"arbitrary property\"", RuntimeKind::Java).is_err()
        );
    }
}
