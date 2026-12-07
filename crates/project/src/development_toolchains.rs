use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result, bail, ensure};
use collections::HashMap;
use futures::StreamExt as _;
use language::{LanguageName, RuntimeToolchainLister, Toolchain};
use serde::{Deserialize, Serialize};
use util::{command::new_command, paths::SanitizedPath};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevelopmentToolKind {
    Java,
    Maven,
    MavenSettings,
    Gradle,
    Node,
    TypeScript,
    PackageManager,
    Python,
    Go,
}

#[derive(Clone, Debug)]
pub struct DevelopmentTool {
    pub name: String,
    pub path: PathBuf,
    pub source: String,
}

#[derive(Debug)]
pub enum ConfiguredToolError {
    Unavailable(anyhow::Error),
    Invalid(anyhow::Error),
}

impl DevelopmentToolKind {
    pub fn from_setting(path: &str) -> Option<Self> {
        Some(match path.strip_prefix("project_environment.")? {
            "java_home" => Self::Java,
            "maven_path" => Self::Maven,
            "maven_settings" => Self::MavenSettings,
            "gradle_path" => Self::Gradle,
            "node_path" => Self::Node,
            "typescript_sdk" => Self::TypeScript,
            "package_manager" => Self::PackageManager,
            "python_path" => Self::Python,
            "go_path" => Self::Go,
            _ => return None,
        })
    }

    pub fn language(self) -> Option<LanguageName> {
        Some(LanguageName::new_static(match self {
            Self::Java => "Java",
            Self::Node => "JavaScript",
            Self::Python => "Python",
            Self::Go => "Go",
            _ => return None,
        }))
    }

    pub fn add_label(self) -> &'static str {
        match self {
            Self::Java => "Add Java Home…",
            Self::Maven => "Add Maven Home…",
            Self::MavenSettings => "Add User Settings File…",
            Self::Gradle => "Add Gradle Home…",
            Self::Node => "Add Node.js Interpreter…",
            Self::TypeScript => "Add TypeScript Compiler…",
            Self::PackageManager => "Add Package Manager…",
            Self::Python => "Add Python Interpreter…",
            Self::Go => "Add Go SDK…",
        }
    }

    pub fn accepts_directories(self) -> bool {
        !matches!(self, Self::MavenSettings | Self::PackageManager)
    }

    pub fn from_toolchain(self, toolchain: Toolchain, source: &str) -> DevelopmentTool {
        let path = if self == Self::Java {
            toolchain
                .as_json
                .get("home")
                .and_then(|value| value.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(toolchain.path.as_ref()))
        } else {
            PathBuf::from(toolchain.path.as_ref())
        };
        DevelopmentTool {
            name: toolchain.name.to_string(),
            path,
            source: source.to_owned(),
        }
    }

    pub async fn inspect(
        self,
        path: PathBuf,
        environment: &HashMap<String, String>,
    ) -> Result<DevelopmentTool> {
        if let Some(language) = self.language()
            && let Some(lister) = RuntimeToolchainLister::for_language(language)
        {
            return Ok(self.from_toolchain(
                lister.resolve(path, Some(environment.clone())).await?,
                "Added manually",
            ));
        }
        let path = resolve_executable(self, &path).await?;
        let name = match self {
            Self::TypeScript => {
                let package = path
                    .parent()
                    .context("SDK has no package directory")?
                    .join("package.json");
                let text = smol::fs::read_to_string(package)
                    .await
                    .context("Cannot read TypeScript package.json")?;
                let package: serde_json::Value = serde_json::from_str(&text)?;
                let version = package
                    .get("version")
                    .and_then(|version| version.as_str())
                    .context("TypeScript package has no version")?;
                format!("TypeScript {version}")
            }
            Self::Maven | Self::Gradle => {
                let installation = path
                    .parent()
                    .and_then(Path::parent)
                    .context("Executable has no installation directory")?;
                let (label, prefix) = if self == Self::Maven {
                    ("Maven", "maven-core-")
                } else {
                    ("Gradle", "gradle-launcher-")
                };
                let mut files = smol::fs::read_dir(installation.join("lib"))
                    .await
                    .context("Choose an installed distribution containing its lib directory")?;
                let mut version = None;
                while let Some(entry) = files.next().await {
                    let entry = entry?;
                    if let Some(name) = entry.file_name().to_str()
                        && let Some(value) = name
                            .strip_prefix(prefix)
                            .and_then(|value| value.strip_suffix(".jar"))
                    {
                        version = Some(value.to_owned());
                        break;
                    }
                }
                format!(
                    "{label} {}",
                    version.context("Cannot identify the distribution version")?
                )
            }
            Self::MavenSettings => {
                let metadata = smol::fs::metadata(&path).await?;
                ensure!(
                    metadata.len() <= 2 * 1024 * 1024,
                    "Settings file exceeds the 2 MB inspection limit"
                );
                let text = smol::fs::read_to_string(&path).await?;
                validate_maven_settings(&text)?;
                "Maven user settings".to_owned()
            }
            Self::PackageManager => {
                let name = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                ensure!(
                    matches!(name, "npm" | "pnpm" | "yarn" | "bun"),
                    "Choose npm, pnpm, yarn or bun"
                );
                // Do not invoke Corepack shims during discovery: that can download a runtime.
                name.to_owned()
            }
            Self::Python => {
                let mut command = new_command(&path);
                command
                    .arg("--version")
                    .envs(environment)
                    .kill_on_drop(true);
                let output = smol::future::race(
                    async { command.output().await.map_err(anyhow::Error::from) },
                    async {
                        smol::Timer::after(Duration::from_secs(3)).await;
                        bail!("Python version check timed out")
                    },
                )
                .await?;
                ensure!(output.status.success(), "Python version check failed");
                let output = format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let version = output
                    .lines()
                    .find(|line| line.starts_with("Python "))
                    .context("Not a Python interpreter")?;
                version.trim().to_owned()
            }
            _ => unreachable!("runtime kinds are handled by RuntimeToolchainLister"),
        };
        Ok(DevelopmentTool {
            name,
            path,
            source: "Added manually".to_owned(),
        })
    }
}

fn environment_value<'a>(environment: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    environment
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

pub fn discovery_paths(
    kind: DevelopmentToolKind,
    environment: &HashMap<String, String>,
    directory: Option<&Path>,
) -> Vec<(PathBuf, String)> {
    let mut paths = Vec::new();
    if kind == DevelopmentToolKind::TypeScript {
        if let Some(directory) = directory {
            for directory in directory.ancestors() {
                paths.push((
                    directory.join(".yarn/sdks/typescript/lib"),
                    "Yarn SDK".to_owned(),
                ));
                paths.push((
                    directory.join("node_modules/typescript/lib"),
                    "Project dependency".to_owned(),
                ));
            }
        }
        return paths;
    }
    let variables: &[&str] = match kind {
        DevelopmentToolKind::Java => &["JAVA_HOME"],
        DevelopmentToolKind::Maven => &["MAVEN_HOME", "M2_HOME"],
        DevelopmentToolKind::Gradle => &["GRADLE_HOME"],
        DevelopmentToolKind::Python => &["VIRTUAL_ENV", "CONDA_PREFIX"],
        DevelopmentToolKind::Go => &["GOROOT"],
        _ => &[],
    };
    for variable in variables {
        if let Some(value) =
            environment_value(environment, variable).filter(|value| !value.is_empty())
        {
            paths.push((PathBuf::from(value), (*variable).to_owned()));
        }
    }
    if kind == DevelopmentToolKind::Python
        && let Some(directory) = directory
    {
        for name in [".venv", "venv"] {
            paths.insert(0, (directory.join(name), "Project environment".to_owned()));
        }
    }
    if kind == DevelopmentToolKind::MavenSettings {
        if let Some(home) = environment_value(
            environment,
            if cfg!(windows) { "USERPROFILE" } else { "HOME" },
        ) {
            paths.push((
                PathBuf::from(home).join(".m2/settings.xml"),
                "Default".to_owned(),
            ));
        }
        return paths;
    }
    if let Some(path) = environment_value(environment, "PATH") {
        for directory in std::env::split_paths(path).filter(|directory| directory.is_absolute()) {
            for executable in executable_names(kind) {
                paths.push((directory.join(executable), "PATH".to_owned()));
            }
        }
    }
    paths
}

pub async fn discover(
    kind: DevelopmentToolKind,
    environment: HashMap<String, String>,
    directory: Option<PathBuf>,
    registered: Vec<PathBuf>,
    existing: Vec<DevelopmentTool>,
    configured: Option<PathBuf>,
) -> (Vec<DevelopmentTool>, Option<ConfiguredToolError>) {
    let mut paths = discovery_paths(kind, &environment, directory.as_deref());
    paths.extend(
        registered
            .into_iter()
            .map(|path| (path, "Added manually".to_owned())),
    );
    if let Some(path) = &configured {
        paths.push((path.clone(), "Configured".to_owned()));
    }
    let mut visited = std::collections::HashSet::new();
    let mut tools: Vec<DevelopmentTool> = Vec::new();
    for tool in existing {
        if !tools
            .iter()
            .any(|existing| same_path(&existing.path, &tool.path))
        {
            tools.push(tool);
        }
    }
    for tool in &tools {
        if let Ok(path) = resolve_executable(kind, &tool.path).await {
            visited.insert(path);
        }
    }
    let mut problem = None;
    for (path, source) in paths {
        let is_configured = configured.as_ref() == Some(&path);
        match resolve_executable(kind, &path).await {
            Ok(resolved) => {
                if !visited.insert(resolved) && !is_configured {
                    continue;
                }
            }
            Err(error) => {
                if is_configured {
                    problem = Some(ConfiguredToolError::Unavailable(error));
                }
                continue;
            }
        }
        match kind.inspect(path, &environment).await {
            Ok(mut tool) => {
                tool.source = source;
                if !tools
                    .iter()
                    .any(|existing| same_path(&existing.path, &tool.path))
                {
                    tools.push(tool);
                }
            }
            Err(error) => {
                if is_configured {
                    problem = Some(ConfiguredToolError::Invalid(error));
                } else {
                    log::debug!("Cannot inspect {kind:?}: {error:#}");
                }
            }
        }
    }
    (tools, problem)
}

pub fn same_path(first: &Path, second: &Path) -> bool {
    if cfg!(windows) {
        first
            .to_string_lossy()
            .eq_ignore_ascii_case(&second.to_string_lossy())
    } else {
        first == second
    }
}

fn executable_names(kind: DevelopmentToolKind) -> &'static [&'static str] {
    match (kind, cfg!(windows)) {
        (DevelopmentToolKind::Java, true) => &["java.exe"],
        (DevelopmentToolKind::Java, false) => &["java"],
        (DevelopmentToolKind::Maven, true) => &["mvn.cmd", "mvn.bat"],
        (DevelopmentToolKind::Maven, false) => &["mvn"],
        (DevelopmentToolKind::Gradle, true) => &["gradle.bat", "gradle.cmd"],
        (DevelopmentToolKind::Gradle, false) => &["gradle"],
        (DevelopmentToolKind::Node, true) => &["node.exe"],
        (DevelopmentToolKind::Node, false) => &["node"],
        (DevelopmentToolKind::Python, true) => &["python.exe"],
        (DevelopmentToolKind::Python, false) => &["python3", "python"],
        (DevelopmentToolKind::Go, true) => &["go.exe"],
        (DevelopmentToolKind::Go, false) => &["go"],
        (DevelopmentToolKind::PackageManager, true) => {
            &["npm.cmd", "pnpm.cmd", "pnpm.exe", "yarn.cmd", "bun.exe"]
        }
        (DevelopmentToolKind::PackageManager, false) => &["npm", "pnpm", "yarn", "bun"],
        (DevelopmentToolKind::MavenSettings | DevelopmentToolKind::TypeScript, _) => &[],
    }
}

async fn resolve_executable(kind: DevelopmentToolKind, path: &Path) -> Result<PathBuf> {
    if kind == DevelopmentToolKind::TypeScript {
        let directory = if path.ends_with("tsserver.js") {
            path.parent().context("SDK has no parent")?.to_path_buf()
        } else if smol::fs::metadata(path.join("tsserver.js")).await.is_ok() {
            path.to_owned()
        } else {
            path.join("lib")
        };
        ensure!(
            smol::fs::metadata(directory.join("tsserver.js"))
                .await
                .is_ok_and(|metadata| metadata.is_file()),
            "Choose a TypeScript SDK containing lib/tsserver.js"
        );
        return Ok(SanitizedPath::new(&smol::fs::canonicalize(directory).await?).to_path_buf());
    }
    let metadata = smol::fs::metadata(path)
        .await
        .context("Path does not exist")?;
    let path = if metadata.is_dir() {
        let mut found = None;
        for directory in [path.to_owned(), path.join("bin"), path.join("Scripts")] {
            for name in executable_names(kind) {
                let candidate = directory.join(name);
                if smol::fs::metadata(&candidate)
                    .await
                    .is_ok_and(|metadata| metadata.is_file())
                {
                    found = Some(candidate);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.context("No matching executable in this directory")?
    } else {
        path.to_owned()
    };
    let path = smol::fs::canonicalize(path).await?;
    Ok(SanitizedPath::new(&path).to_path_buf())
}

fn validate_maven_settings(text: &str) -> Result<()> {
    let mut reader = quick_xml::Reader::from_str(text);
    let mut root = false;
    let mut depth = 0;
    loop {
        match reader.read_event()? {
            quick_xml::events::Event::DocType(_) => {
                bail!("DOCTYPE is not supported in settings inspection")
            }
            quick_xml::events::Event::Start(element) => {
                if depth == 0 {
                    ensure!(
                        !root && element.local_name().as_ref() == b"settings",
                        "Choose a Maven settings.xml file"
                    );
                    root = true;
                }
                depth += 1;
            }
            quick_xml::events::Event::Empty(element) if depth == 0 => {
                ensure!(
                    !root && element.local_name().as_ref() == b"settings",
                    "Choose a Maven settings.xml file"
                );
                root = true;
            }
            quick_xml::events::Event::End(_) => {
                depth -= 1;
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    ensure!(root, "Settings file is empty");
    ensure!(depth == 0, "Settings file is incomplete");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_local_distributions_without_executing_their_launchers() {
        smol::block_on(async {
            let temporary = tempfile::tempdir().unwrap();
            let maven = temporary.path().join("maven");
            std::fs::create_dir_all(maven.join("bin")).unwrap();
            std::fs::create_dir_all(maven.join("lib")).unwrap();
            std::fs::write(
                maven
                    .join("bin")
                    .join(if cfg!(windows) { "mvn.cmd" } else { "mvn" }),
                "This must never execute",
            )
            .unwrap();
            std::fs::write(maven.join("lib/maven-core-3.9.16.jar"), "").unwrap();
            let tool = DevelopmentToolKind::Maven
                .inspect(maven, &HashMap::default())
                .await
                .unwrap();
            assert_eq!(tool.name, "Maven 3.9.16");
            let sdk = temporary.path().join("typescript");
            std::fs::create_dir_all(sdk.join("lib")).unwrap();
            std::fs::write(
                sdk.join("package.json"),
                r#"{"name":"typescript","version":"5.8.3"}"#,
            )
            .unwrap();
            std::fs::write(sdk.join("lib/tsserver.js"), "").unwrap();
            let tool = DevelopmentToolKind::TypeScript
                .inspect(sdk.clone(), &HashMap::default())
                .await
                .unwrap();
            assert_eq!(tool.name, "TypeScript 5.8.3");
            assert!(tool.path.ends_with("lib"));
            let (tools, problem) = discover(
                DevelopmentToolKind::TypeScript,
                HashMap::default(),
                None,
                vec![sdk.clone(), sdk.join("lib")],
                Vec::new(),
                Some(temporary.path().join("missing")),
            )
            .await;
            assert_eq!(tools.len(), 1);
            assert!(matches!(problem, Some(ConfiguredToolError::Unavailable(_))));
        });
    }

    #[test]
    fn environment_discovery_is_case_insensitive_and_does_not_use_relative_path_entries() {
        let environment = HashMap::from_iter([
            ("java_home".to_owned(), "/jdk".to_owned()),
            (
                "Path".to_owned(),
                std::env::join_paths([
                    Path::new("relative"),
                    Path::new(if cfg!(windows) { "C:/tools" } else { "/tools" }),
                ])
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            ),
        ]);
        let paths = discovery_paths(DevelopmentToolKind::Java, &environment, None);
        assert_eq!(paths[0], (PathBuf::from("/jdk"), "JAVA_HOME".to_owned()));
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn validates_settings_without_exposing_or_resolving_entities() {
        assert!(validate_maven_settings("<settings><servers/></settings>").is_ok());
        assert!(validate_maven_settings("<project/>").is_err());
        assert!(validate_maven_settings("<settings><servers></settings>").is_err());
        assert!(validate_maven_settings("<settings>").is_err());
        assert!(validate_maven_settings("<settings/><settings/>").is_err());
        assert!(
            validate_maven_settings("<!DOCTYPE settings SYSTEM 'file:///secret'><settings/>")
                .is_err()
        );
    }
}
