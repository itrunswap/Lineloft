use crate::NodeRuntime;
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use smol::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub enum ManagedToolset {
    Web,
    Python,
}

impl ManagedToolset {
    fn files(self) -> (&'static str, &'static str) {
        match self {
            Self::Web => (
                include_str!("../toolsets/web/package.json"),
                include_str!("../toolsets/web/package-lock.json"),
            ),
            Self::Python => (
                include_str!("../toolsets/python/package.json"),
                include_str!("../toolsets/python/package-lock.json"),
            ),
        }
    }

    pub fn version(self, package: &str) -> Result<semver::Version> {
        let (manifest, _) = self.files();
        let manifest: Value = serde_json::from_str(manifest)?;
        let version = manifest
            .get("dependencies")
            .and_then(|values| values.get(package))
            .or_else(|| {
                manifest
                    .get("devDependencies")
                    .and_then(|values| values.get(package))
            })
            .and_then(Value::as_str)
            .context("Package is absent from the Lineloft tool manifest")?;
        Ok(semver::Version::parse(version)?)
    }

    fn fingerprint(self) -> String {
        let (manifest, lock) = self.files();
        let mut digest = Sha256::new();
        digest.update(manifest);
        digest.update(lock);
        format!("{:x}", digest.finalize())
    }

    pub fn directory(self, container: &Path) -> PathBuf {
        container.join(format!("lineloft-{}", self.fingerprint()))
    }

    pub async fn cached(self, container: &Path) -> Option<PathBuf> {
        let directory = self.directory(container);
        match self.validate_installation(&directory).await {
            Ok(()) => Some(directory),
            Err(error) => {
                log::debug!(
                    "Managed language tools unavailable at {}: {error:#}",
                    directory.display()
                );
                None
            }
        }
    }

    fn validate_lock(self) -> Result<()> {
        let (manifest, lock) = self.files();
        let manifest: Value = serde_json::from_str(manifest)?;
        let lock: Value = serde_json::from_str(lock)?;
        let packages = lock["packages"]
            .as_object()
            .context("Tool lock has no packages")?;
        for (path, package) in packages.iter().filter(|(path, _)| !path.is_empty()) {
            ensure!(
                package["resolved"]
                    .as_str()
                    .is_some_and(|url| url.starts_with("https://registry.npmjs.org/")),
                "Unexpected tool registry for {path}"
            );
            ensure!(
                package["integrity"]
                    .as_str()
                    .is_some_and(|hash| hash.starts_with("sha512-")),
                "Missing integrity for {path}"
            );
        }
        for group in ["dependencies", "devDependencies"] {
            if let Some(dependencies) = manifest[group].as_object() {
                for (package, version) in dependencies {
                    ensure!(
                        packages
                            .get(&format!("node_modules/{package}"))
                            .and_then(|entry| entry.get("version"))
                            == Some(version),
                        "Tool lock differs from manifest for {package}"
                    );
                }
            }
        }
        Ok(())
    }

    async fn validate_installation(self, directory: &Path) -> Result<()> {
        ensure!(
            fs::read_to_string(directory.join(".lineloft-complete")).await? == self.fingerprint(),
            "Incomplete language tools"
        );
        let manifest: Value = serde_json::from_str(self.files().0)?;
        for group in ["dependencies", "devDependencies"] {
            if let Some(dependencies) = manifest[group].as_object() {
                for (package, version) in dependencies {
                    let installed: Value = serde_json::from_str(
                        &fs::read_to_string(
                            directory
                                .join("node_modules")
                                .join(package)
                                .join("package.json"),
                        )
                        .await?,
                    )?;
                    ensure!(
                        installed.get("version") == Some(version),
                        "Installed tool version differs for {package}"
                    );
                }
            }
        }
        Ok(())
    }

    pub async fn install(self, node: &NodeRuntime, container: &Path) -> Result<PathBuf> {
        self.validate_lock()?;
        let _lock = util::fs::acquire_install_lock(container).await?;
        if let Some(directory) = self.cached(container).await {
            return Ok(directory);
        }
        let container = container.to_path_buf();
        let staging = smol::unblock(move || {
            tempfile::Builder::new()
                .prefix(".lineloft-install-")
                .tempdir_in(container)
        })
        .await?;
        let (manifest, package_lock) = self.files();
        fs::write(staging.path().join("package.json"), manifest).await?;
        fs::write(staging.path().join("package-lock.json"), package_lock).await?;
        let output = node
            .run_npm_subcommand(
                Some(staging.path()),
                "ci",
                &[
                    "--ignore-scripts",
                    "--include=dev",
                    "--no-audit",
                    "--no-fund",
                    "--prefer-offline",
                    "--fetch-retries=1",
                    "--fetch-timeout=30000",
                ],
            )
            .await
            .context("Cannot install fixed language tools; previous installations were retained")?;
        ensure!(
            output.status.success(),
            "Language tool installation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        fs::write(
            staging.path().join(".lineloft-complete"),
            self.fingerprint(),
        )
        .await?;
        self.validate_installation(staging.path()).await?;
        let container = staging
            .path()
            .parent()
            .context("Tool staging directory has no parent")?;
        let destination = self.directory(container);
        if fs::metadata(&destination).await.is_ok() {
            // A damaged same-version cache is retained for inspection. Never remove a running installation.
            let quarantine = tempfile::Builder::new()
                .prefix(".lineloft-damaged-")
                .tempdir_in(container)?;
            fs::rename(&destination, quarantine.path().join("tools")).await?;
            let retained = quarantine.keep();
            log::warn!("Retained damaged language tools at {}", retained.display());
        }
        fs::rename(staging.path(), &destination)
            .await
            .context("Cannot activate verified language tools")?;
        Ok(destination)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires explicit Node/npm paths and a disposable cache; may download locked npm packages"]
    fn managed_toolset_installs_and_reuses_real_tools() {
        smol::block_on(async {
            let node = std::env::var_os("LINELOFT_TEST_NODE").expect("LINELOFT_TEST_NODE");
            let npm = std::env::var_os("LINELOFT_TEST_NPM").expect("LINELOFT_TEST_NPM");
            let cache = PathBuf::from(
                std::env::var_os("LINELOFT_TEST_TOOL_CACHE").expect("LINELOFT_TEST_TOOL_CACHE"),
            );
            let options = crate::NodeBinaryOptions {
                use_paths: Some((node.into(), npm.into())),
                ..Default::default()
            };
            let runtime = NodeRuntime::new(
                std::sync::Arc::new(http_client::BlockedHttpClient),
                None,
                watch::channel(Some(options)).1,
            );
            for (name, toolset) in [
                ("web", ManagedToolset::Web),
                ("python", ManagedToolset::Python),
            ] {
                let root = cache.join(name);
                let (first, concurrent) = futures::future::join(
                    toolset.install(&runtime, &root),
                    toolset.install(&runtime, &root),
                )
                .await;
                let first = first.unwrap();
                assert_eq!(concurrent.unwrap(), first);
                assert_eq!(toolset.cached(&root).await, Some(first.clone()));
                println!("Verified {name}: {}", first.display());
            }
        });
    }

    #[test]
    fn locked_tools_have_integrity_and_exact_versions() {
        for toolset in [ManagedToolset::Web, ManagedToolset::Python] {
            toolset.validate_lock().unwrap();
        }
        assert_eq!(
            ManagedToolset::Web
                .version("@vtsls/language-server")
                .unwrap()
                .to_string(),
            "0.2.9"
        );
        assert_eq!(
            ManagedToolset::Python
                .version("basedpyright")
                .unwrap()
                .to_string(),
            "1.39.10"
        );
    }

    #[test]
    fn incomplete_or_damaged_installations_are_not_reused() {
        smol::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let toolset = ManagedToolset::Python;
            let cache = toolset.directory(directory.path());
            fs::create_dir_all(cache.join("node_modules/basedpyright"))
                .await
                .unwrap();
            fs::write(cache.join(".lineloft-complete"), toolset.fingerprint())
                .await
                .unwrap();
            fs::write(
                cache.join("node_modules/basedpyright/package.json"),
                r#"{"version":"0.0.0"}"#,
            )
            .await
            .unwrap();
            assert!(toolset.cached(directory.path()).await.is_none());
            fs::write(
                cache.join("node_modules/basedpyright/package.json"),
                r#"{"version":"1.39.10"}"#,
            )
            .await
            .unwrap();
            assert_eq!(toolset.cached(directory.path()).await, Some(cache));
        });
    }
}
