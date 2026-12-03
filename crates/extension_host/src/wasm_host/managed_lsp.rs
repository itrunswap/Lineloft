//! Product-owned tool installations for the reviewed Java and Vue extensions.
//! Extension language/DAP behavior is retained; only dependency acquisition
//! and the Java VM launch arguments are supplied by this versioned policy.

use super::WasmState;
use anyhow::{Context as _, Result, ensure};
use extension::{Command, WorktreeDelegate};
use futures::FutureExt as _;
use node_runtime::ManagedToolset;
use semver::{Version, VersionReq};
use serde_json::{Value, json};
use settings::Settings as _;
use sha2::{Digest as _, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

static TOOL_MANIFEST: LazyLock<Result<Value, serde_json::Error>> = LazyLock::new(|| {
    serde_json::from_slice(include_bytes!(
        "../../../../assets/language_tools/manifest.json"
    ))
});

fn tool_manifest() -> Result<&'static Value> {
    TOOL_MANIFEST
        .as_ref()
        .map_err(|error| anyhow::anyhow!("Invalid language tools manifest: {error}"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ManagedServer {
    Java,
    Vue,
}

impl ManagedServer {
    pub fn find(state: &WasmState, server: &str) -> Option<Self> {
        Self::for_extension(&state.manifest.id, server)
    }

    fn for_extension(extension: &str, server: &str) -> Option<Self> {
        match (extension, server) {
            ("java", "jdtls") => Some(Self::Java),
            ("vue", project::service_resources::VUE_LANGUAGE_SERVER_NAME) => Some(Self::Vue),
            _ => None,
        }
    }

    pub fn require_compatible(self, state: &WasmState) -> Result<()> {
        let result = self.check_version(&state.manifest.version);
        if let Err(error) = &result {
            log::warn!("{error}");
        }
        result
    }

    fn check_version(self, installed: &str) -> Result<()> {
        let extension = match self {
            Self::Java => "java",
            Self::Vue => "vue",
        };
        let requirement = tool_manifest()?["managed_extension_versions"][extension]
            .as_str()
            .context("Managed extension version requirement is missing")?;
        let compatible = VersionReq::parse(requirement)?;
        ensure!(
            Version::parse(installed).is_ok_and(|version| compatible.matches(&version)),
            "Lineloft does not manage {extension} extension version {installed}. Install a compatible version ({requirement}) or configure an explicit language server command."
        );
        Ok(())
    }
}

pub(super) async fn web_tools(state: &mut WasmState) -> Result<PathBuf> {
    ManagedToolset::Web
        .install(
            &state.host.node_runtime,
            &paths::languages_dir().join("vtsls"),
        )
        .await
}

pub(super) async fn vue_command(state: &mut WasmState) -> Result<Command> {
    let tools = web_tools(state).await?;
    Ok(Command {
        command: state.host.node_runtime.binary_path().await?,
        args: vec![
            tools
                .join("node_modules/@vue/language-server/bin/vue-language-server.js")
                .to_string_lossy()
                .into_owned(),
            "--stdio".into(),
        ],
        env: Vec::new(),
    })
}

pub(super) async fn vue_options(
    state: &mut WasmState,
    existing: Option<String>,
) -> Result<Option<String>> {
    let tools = web_tools(state).await?;
    let mut options = json!({"typescript":{"tsdk":tools.join("node_modules/typescript/lib")},"vue":{"hybridMode":true}});
    if let Some(existing) = existing {
        util::merge_json_value_into(serde_json::from_str(&existing)?, &mut options);
    }
    Ok(Some(serde_json::to_string(&options)?))
}

pub(super) async fn vue_plugin(
    state: &mut WasmState,
    target: &str,
    initialization: bool,
) -> Result<Option<String>> {
    if !matches!(
        (target, initialization),
        ("vtsls", false) | ("typescript-language-server", true)
    ) {
        return Ok(None);
    }
    let tools = web_tools(state).await?;
    let plugin = json!({"name":"@vue/typescript-plugin", "location":tools, "languages":["vue", "vue.js"], "configNamespace":"typescript", "enableForWorkspaceTypeScriptVersions":true});
    let options = if initialization {
        json!({"plugins":[plugin]})
    } else {
        json!({"vtsls":{"tsserver":{"globalPlugins":[plugin]}}})
    };
    Ok(Some(serde_json::to_string(&options)?))
}

pub(super) struct JavaLaunch {
    arguments: Vec<String>,
    java: PathBuf,
    proxy: PathBuf,
    settings: Value,
}

impl JavaLaunch {
    pub fn settings(&self) -> Value {
        self.settings.clone()
    }

    pub fn apply(self, command: &mut Command, extension_work_dir: &Path) {
        // The extension has now loaded the same fixed debug plugin and recorded
        // its workspace. Preserve its Java DAP implementation and LSP proxy,
        // while avoiding a Python launcher and its 1 GiB minimum heap.
        command.command = self.proxy;
        command.args = vec![
            extension_work_dir.to_string_lossy().into_owned(),
            self.java.to_string_lossy().into_owned(),
        ];
        command.args.extend(self.arguments);
    }
}

pub(super) async fn prepare_java(
    state: &mut WasmState,
    worktree: &Arc<dyn WorktreeDelegate>,
) -> Result<Option<JavaLaunch>> {
    let worktree_id = worktree.id();
    let config = state
        .on_main_thread(move |cx| {
            async move {
                cx.update(|cx| {
                    project::project_settings::ProjectSettings::get(
                        Some(settings::SettingsLocation {
                            worktree_id: settings::WorktreeId::from_proto(worktree_id),
                            path: util::rel_path::RelPath::empty(),
                        }),
                        cx,
                    )
                    .lsp
                    .get(&lsp::LanguageServerName::new_static("jdtls"))
                    .and_then(|settings| settings.settings.clone())
                    .unwrap_or_else(|| json!({}))
                })
            }
            .boxed_local()
        })
        .await;
    // An explicit launcher selects a user-managed distribution. Do not mix its
    // VM arguments or plugin versions with the product-managed distribution.
    if has_custom_java_launcher(&config) {
        return Ok(None);
    }
    ManagedServer::Java.require_compatible(state)?;
    let manifest = &tool_manifest()?["java"];
    let minimum_java_version = manifest["jdtls"]["minimum_java_version"]
        .as_u64()
        .context("The JDTLS manifest is missing the minimum Java runtime version")?;
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let root = paths::languages_dir().join("lineloft-java");
    let java_home = if let Some(home) = config["java_home"].as_str() {
        configured_path(home, worktree.as_ref())
    } else if config["jdk_auto_download"] == false {
        let environment = worktree.shell_env().await;
        environment.iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("JAVA_HOME"))
            .map(|(_, value)| PathBuf::from(value))
            .with_context(|| format!("Automatic service JDK download is disabled. Configure lsp.jdtls.settings.java_home or JAVA_HOME with JDK {minimum_java_version} or newer"))?
    } else {
        let artifact = &manifest["service_jdk"]["assets"][&platform];
        ensure!(
            !artifact.is_null(),
            "No managed JDK for {platform}; configure lsp.jdtls.settings.java_home with JDK {minimum_java_version} or newer"
        );
        install_asset(state, &root.join("jdk"), artifact)
            .await?
            .join(
                artifact["home"]
                    .as_str()
                    .context("JDK manifest has no home")?,
            )
    };
    let release = smol::fs::read_to_string(java_home.join("release"))
        .await
        .context("Cannot read service JDK release file")?;
    validate_java_release(&release, minimum_java_version)?;
    let java = java_home
        .join("bin")
        .join(if cfg!(windows) { "java.exe" } else { "java" });
    ensure!(
        smol::fs::metadata(&java).await?.is_file(),
        "Service Java executable is missing"
    );
    let jdtls = install_asset(state, &root.join("jdtls"), &manifest["jdtls"]).await?;
    let proxy = if let Some(path) = config["lsp_proxy_path"].as_str() {
        configured_path(path, worktree.as_ref())
    } else {
        install_asset(
            state,
            &root.join("proxy"),
            &manifest["proxy"]["assets"][&platform],
        )
        .await?
        .join(if cfg!(windows) {
            "java-lsp-proxy.exe"
        } else {
            "java-lsp-proxy"
        })
    };
    let debug = if let Some(path) = config["java_debug_jar"].as_str() {
        configured_path(path, worktree.as_ref())
    } else {
        let artifact = &manifest["debug_plugin"];
        install_asset(state, &root.join("debug"), artifact)
            .await?
            .join(
                artifact["filename"]
                    .as_str()
                    .context("Missing Java Debug filename")?,
            )
    };
    let lombok = if config["lombok_support"] == false
        || config.pointer("/java/jdt/ls/lombokSupport/enabled") == Some(&Value::Bool(false))
    {
        None
    } else if let Some(path) = config["lombok_jar"].as_str() {
        Some(configured_path(path, worktree.as_ref()))
    } else {
        let artifact = &manifest["lombok"];
        Some(
            install_asset(state, &root.join("lombok"), artifact)
                .await?
                .join(
                    artifact["filename"]
                        .as_str()
                        .context("Missing Lombok filename")?,
                ),
        )
    };
    let heap_min = config["min_memory"].as_str().unwrap_or("128m");
    let heap_max = config["max_memory"].as_str().unwrap_or("512m");
    ensure!(
        heap_bytes(heap_min).is_some() && heap_bytes(heap_max).is_some(),
        "Java heap sizes must be positive numbers ending in k, m or g"
    );
    ensure!(
        heap_bytes(heap_min) <= heap_bytes(heap_max),
        "Java minimum heap exceeds maximum heap"
    );
    let launcher = find_launcher(&jdtls.join("plugins")).await?;
    let config_directory = match std::env::consts::OS {
        "windows" => "config_win",
        "macos" => "config_mac",
        _ => "config_linux",
    };
    let workspace_key = format!(
        "{:x}",
        Sha256::digest(format!(
            "{}:{}:{}",
            worktree.root_path(),
            worktree_id,
            java_home.display()
        ))
    );
    let data = config["jdtls_data_directory"]
        .as_str()
        .map(|path| configured_path(path, worktree.as_ref()))
        .unwrap_or_else(|| root.join("workspaces").join(workspace_key));
    smol::fs::create_dir_all(&data).await?;
    let mut arguments = vec![
        "-Declipse.application=org.eclipse.jdt.ls.core.id1".into(),
        "-Dosgi.bundles.defaultStartLevel=4".into(),
        "-Declipse.product=org.eclipse.jdt.ls.core.product".into(),
        format!(
            "-Dosgi.sharedConfiguration.area={}",
            jdtls.join(config_directory).display()
        ),
        "-Dosgi.sharedConfiguration.area.readOnly=true".into(),
        "-Dosgi.configuration.cascaded=true".into(),
        "-Djava.import.generatesMetadataFilesAtProjectRoot=false".into(),
        format!("-Xms{heap_min}"),
        format!("-Xmx{heap_max}"),
        "--add-modules=ALL-SYSTEM".into(),
        "--add-opens=java.base/java.util=ALL-UNNAMED".into(),
        "--add-opens=java.base/java.lang=ALL-UNNAMED".into(),
    ];
    if let Some(lombok) = &lombok {
        arguments.push(format!("-javaagent:{}", lombok.display()));
    }
    arguments.extend([
        "-jar".into(),
        launcher.to_string_lossy().into_owned(),
        "-configuration".into(),
        data.join(".lineloft-osgi").to_string_lossy().into_owned(),
        "-data".into(),
        data.to_string_lossy().into_owned(),
    ]);
    let settings = json!({"java_home":java_home,"jdtls_launcher":java,"java_debug_jar":debug,"lsp_proxy_path":proxy,"lombok_jar":lombok,"check_updates":"never","jdk_auto_download":false,"min_memory":heap_min,"max_memory":heap_max,"java":{"import":{"gradle":{"enabled":false}}}});
    Ok(Some(JavaLaunch {
        arguments,
        java,
        proxy,
        settings,
    }))
}

fn has_custom_java_launcher(config: &Value) -> bool {
    config["jdtls_launcher"]
        .as_str()
        .is_some_and(|path| !path.trim().is_empty())
}

fn validate_java_release(release: &str, minimum_version: u64) -> Result<()> {
    let major = release
        .lines()
        .find_map(|line| line.strip_prefix("JAVA_VERSION=\""))
        .and_then(|version| version.split(['.', '"', '-', '+']).next())
        .and_then(|value| value.parse::<u64>().ok());
    ensure!(
        major.is_some_and(|major| major >= minimum_version),
        "Managed JDTLS requires a service JDK {minimum_version} or newer. Project JDK is configured separately."
    );
    Ok(())
}

fn configured_path(value: &str, worktree: &dyn WorktreeDelegate) -> PathBuf {
    let path = Path::new(value);
    if let Ok(relative) = path.strip_prefix("~") {
        util::paths::home_dir().join(relative)
    } else if path.is_absolute() {
        path.to_path_buf()
    } else {
        PathBuf::from(worktree.root_path()).join(path)
    }
}

fn heap_bytes(value: &str) -> Option<u64> {
    let multiplier = match value.as_bytes().last()?.to_ascii_lowercase() {
        b'k' => 1024,
        b'm' => 1024 * 1024,
        b'g' => 1024 * 1024 * 1024,
        _ => return None,
    };
    let amount = value
        .get(..value.len().checked_sub(1)?)?
        .parse::<u64>()
        .ok()?;
    (amount > 0).then_some(amount)?.checked_mul(multiplier)
}

async fn find_launcher(path: &Path) -> Result<PathBuf> {
    use futures::StreamExt as _;
    let mut entries = smol::fs::read_dir(path).await?;
    while let Some(entry) = entries.next().await {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("org.eclipse.equinox.launcher_") && name.ends_with(".jar") {
            return Ok(entry.path());
        }
    }
    anyhow::bail!("JDTLS archive has no Equinox launcher")
}

async fn install_asset(state: &mut WasmState, root: &Path, artifact: &Value) -> Result<PathBuf> {
    let digest = artifact["sha256"]
        .as_str()
        .context("Managed artifact has no SHA-256")?;
    ensure!(
        digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "Invalid artifact digest"
    );
    let url = artifact["url"]
        .as_str()
        .context("Managed artifact has no URL")?;
    let filename = artifact["filename"]
        .as_str()
        .context("Managed artifact has no filename")?;
    let _lock = util::fs::acquire_install_lock(root).await?;
    let destination = root.join(digest);
    if smol::fs::read_to_string(destination.join(".lineloft-complete"))
        .await
        .ok()
        .as_deref()
        == Some(digest)
        && artifact_complete(&destination, artifact).await?
    {
        return Ok(destination);
    }
    let staging = tempfile::Builder::new()
        .prefix(".lineloft-java-")
        .tempdir_in(root)?;
    let extracted = staging.path().join("content");
    if filename.ends_with(".jar") {
        http_client::github_download::download_server_raw_binary(
            state.host.http_client.as_ref(),
            url,
            Some(digest),
            &extracted,
            filename,
        )
        .await?;
    } else {
        let kind = if filename.ends_with(".zip") {
            http_client::github::AssetKind::Zip
        } else {
            http_client::github::AssetKind::TarGz
        };
        http_client::github_download::download_server_binary(
            state.host.http_client.as_ref(),
            url,
            Some(digest),
            &extracted,
            kind,
        )
        .await?;
    }
    ensure!(
        artifact_complete(&extracted, artifact).await?,
        "Verified archive is missing required files"
    );
    smol::fs::write(extracted.join(".lineloft-complete"), digest).await?;
    if smol::fs::metadata(&destination).await.is_ok() {
        let quarantine = tempfile::Builder::new()
            .prefix(".lineloft-damaged-")
            .tempdir_in(root)?;
        smol::fs::rename(&destination, quarantine.path().join("tools")).await?;
        log::warn!(
            "Retained damaged Java tools at {}",
            quarantine.keep().display()
        );
    }
    smol::fs::rename(&extracted, &destination).await?;
    Ok(destination)
}

async fn artifact_complete(directory: &Path, artifact: &Value) -> Result<bool> {
    for path in artifact["required"]
        .as_array()
        .context("Managed artifact has no required files")?
    {
        if smol::fs::metadata(directory.join(path.as_str().context("Invalid required path")?))
            .await
            .is_err()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_server_accepts_compatible_patches_and_rejects_other_versions() {
        let manifest = tool_manifest().unwrap();
        for (server, extension, server_name, newer_patch, next_minor) in [
            (ManagedServer::Java, "java", "jdtls", "6.8.31", "6.9.0"),
            (
                ManagedServer::Vue,
                "vue",
                project::service_resources::VUE_LANGUAGE_SERVER_NAME,
                "0.4.2",
                "0.5.0",
            ),
        ] {
            assert_eq!(
                ManagedServer::for_extension(extension, server_name),
                Some(server)
            );
            assert_eq!(
                ManagedServer::for_extension(extension, "other-server"),
                None
            );
            assert_eq!(
                ManagedServer::for_extension("other-extension", server_name),
                None
            );
            let pinned = manifest["extensions"][extension].as_str().unwrap();
            server.check_version(pinned).unwrap();
            server.check_version(newer_patch).unwrap();
            for unsupported in [next_minor, "0.0.1", "999.0.0", "invalid"] {
                let error = server.check_version(unsupported).unwrap_err().to_string();
                assert!(error.contains(unsupported) && error.contains("Lineloft does not manage"));
            }
        }
    }

    #[test]
    fn local_service_jdk_uses_the_distribution_minimum() {
        let minimum = tool_manifest().unwrap()["java"]["jdtls"]["minimum_java_version"]
            .as_u64()
            .unwrap();
        assert_eq!(minimum, 21);
        validate_java_release("JAVA_VERSION=\"21.0.11\"", minimum).unwrap();
        validate_java_release("JAVA_VERSION=\"25+8\"", minimum).unwrap();
        assert!(validate_java_release("JAVA_VERSION=\"17.0.18\"", minimum).is_err());
        assert!(validate_java_release("", minimum).is_err());
        assert!(has_custom_java_launcher(&json!({"jdtls_launcher": "java"})));
        for config in [
            json!({}),
            json!({"jdtls_launcher": null}),
            json!({"jdtls_launcher": " "}),
        ] {
            assert!(!has_custom_java_launcher(&config));
        }
    }

    #[test]
    fn heap_values_reject_flags_zero_and_overflow() {
        assert_eq!(heap_bytes("128m"), Some(128 * 1024 * 1024));
        for value in [
            "0m",
            "-Xmx1G",
            "18446744073709551615g",
            "512",
            "1g -agentlib:x",
        ] {
            assert_eq!(heap_bytes(value), None);
        }
    }
}
