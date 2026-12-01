use std::{collections::BTreeMap, path::Path, sync::Arc};

use anyhow::{Context as _, Result};
use fs::Fs;
use quick_xml::{Reader, events::Event};
use util::rel_path::RelPath;

use crate::development_environment::{DetectedProject, ProjectKind};

#[derive(Clone, Debug)]
pub struct DevelopmentProject {
    pub root: DetectedProject,
    pub modules: Vec<DetectedProject>,
    pub issues: Vec<String>,
}

pub async fn group_projects(
    fs: &Arc<dyn Fs>,
    worktree_root: &Path,
    detected: Vec<DetectedProject>,
) -> Vec<DevelopmentProject> {
    let mut parents = BTreeMap::new();
    let mut issues = BTreeMap::<Arc<RelPath>, Vec<String>>::new();
    for project in &detected {
        let directory = worktree_root.join(project.path.as_std_path());
        if project.kinds.contains(&ProjectKind::Maven) {
            match load_manifest(fs, &directory.join("pom.xml"))
                .await
                .and_then(|text| maven_modules(&text))
            {
                Ok(modules) => {
                    for module in modules {
                        let path = util::paths::normalize_path(&directory.join(&module));
                        // An external reactor member does not inherit path-scoped settings.
                        // Keep it independent until an imported model can represent that relation.
                        let Ok(relative) = path.strip_prefix(&directory) else {
                            issues.entry(project.path.clone()).or_default().push(format!(
                                "Module {module} is outside this build root; configure it separately."
                            ));
                            continue;
                        };
                        let Ok(relative) = RelPath::new(relative, util::paths::PathStyle::local())
                        else {
                            continue;
                        };
                        let child = project.path.join(relative.as_ref());
                        if child.as_unix_str() == project.path.as_unix_str()
                            || module.contains("${")
                        {
                            issues
                                .entry(project.path.clone())
                                .or_default()
                                .push(format!(
                                    "Module {module} requires Maven project-model resolution."
                                ));
                            continue;
                        }
                        if detected.iter().any(|candidate| {
                            candidate.path.as_unix_str() == child.as_unix_str()
                                && candidate.kinds.contains(&ProjectKind::Maven)
                        }) {
                            parents.insert(Arc::from(child), project.path.clone());
                        }
                    }
                }
                Err(error) => issues
                    .entry(project.path.clone())
                    .or_default()
                    .push(format!(
                        "Cannot read Maven modules in {}: {error}",
                        project.path.as_std_path().join("pom.xml").display()
                    )),
            }
        }
        if project.kinds.contains(&ProjectKind::Node) {
            let patterns = async {
                let text = load_manifest(fs, &directory.join("package.json")).await?;
                let mut patterns = node_workspace_patterns(&text)?;
                let pnpm_workspace = directory.join("pnpm-workspace.yaml");
                if fs.is_file(&pnpm_workspace).await {
                    let text = load_manifest(fs, &pnpm_workspace).await?;
                    let workspace: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
                    if let Some(packages) = workspace
                        .get("packages")
                        .and_then(|packages| packages.as_sequence())
                    {
                        patterns.extend(
                            packages
                                .iter()
                                .filter_map(|value| value.as_str().map(str::to_owned)),
                        );
                    }
                }
                anyhow::Ok(patterns)
            }
            .await;
            match patterns {
                Ok(patterns) => {
                    let exclusions = patterns
                        .iter()
                        .filter_map(|pattern| pattern.strip_prefix('!'))
                        .map(|pattern| {
                            globset::GlobBuilder::new(pattern)
                                .literal_separator(true)
                                .build()
                                .map(|glob| glob.compile_matcher())
                        })
                        .collect::<Result<Vec<_>, _>>();
                    let exclusions = match exclusions {
                        Ok(exclusions) => exclusions,
                        Err(error) => {
                            issues
                                .entry(project.path.clone())
                                .or_default()
                                .push(format!("Invalid workspace exclusion: {error}"));
                            continue;
                        }
                    };
                    for pattern in patterns {
                        if pattern.starts_with('!') {
                            continue;
                        }
                        let matcher = match globset::GlobBuilder::new(&pattern)
                            .literal_separator(true)
                            .build()
                        {
                            Ok(pattern) => pattern.compile_matcher(),
                            Err(error) => {
                                issues
                                    .entry(project.path.clone())
                                    .or_default()
                                    .push(format!("Invalid workspace pattern {pattern}: {error}"));
                                continue;
                            }
                        };
                        for candidate in &detected {
                            if !candidate.kinds.contains(&ProjectKind::Node)
                                || candidate.path == project.path
                            {
                                continue;
                            }
                            if let Ok(relative) = candidate.path.strip_prefix(&project.path)
                                && matcher.is_match(relative.as_std_path())
                                && !exclusions
                                    .iter()
                                    .any(|excluded| excluded.is_match(relative.as_std_path()))
                            {
                                parents
                                    .entry(candidate.path.clone())
                                    .and_modify(|parent| {
                                        if project.path.as_unix_str().len()
                                            > parent.as_unix_str().len()
                                        {
                                            *parent = project.path.clone();
                                        }
                                    })
                                    .or_insert_with(|| project.path.clone());
                            }
                        }
                    }
                }
                Err(error) => issues
                    .entry(project.path.clone())
                    .or_default()
                    .push(format!("Cannot read Node workspace: {error}")),
            }
        }
    }
    let mut groups = BTreeMap::<Arc<RelPath>, DevelopmentProject>::new();
    for project in &detected {
        if !parents.contains_key(&project.path) {
            groups.insert(
                project.path.clone(),
                DevelopmentProject {
                    root: project.clone(),
                    modules: Vec::new(),
                    issues: issues.remove(&project.path).unwrap_or_default(),
                },
            );
        }
    }
    for project in detected {
        let mut root = &project.path;
        while let Some(parent) = parents.get(root) {
            root = parent;
        }
        if root != &project.path
            && let Some(group) = groups.get_mut(root)
        {
            group
                .issues
                .extend(issues.remove(&project.path).unwrap_or_default());
            group.modules.push(project);
        }
    }
    groups.into_values().collect()
}

async fn load_manifest(fs: &Arc<dyn Fs>, path: &Path) -> Result<String> {
    let metadata = fs
        .metadata(path)
        .await?
        .context("Manifest no longer exists")?;
    anyhow::ensure!(
        metadata.len <= 2 * 1024 * 1024,
        "Manifest exceeds the 2 MB inspection limit"
    );
    fs.load(path).await
}

pub(crate) fn maven_modules(text: &str) -> Result<Vec<String>> {
    let mut reader = Reader::from_str(text);
    let mut elements = Vec::new();
    let mut modules = Vec::new();
    let mut saw_project = false;
    loop {
        let event = reader.read_event()?;
        if elements.is_empty() {
            match &event {
                Event::Start(element) | Event::Empty(element) => {
                    anyhow::ensure!(
                        !saw_project && element.local_name().as_ref() == b"project",
                        "Expected one <project> root"
                    );
                    saw_project = true;
                }
                Event::Text(text) => anyhow::ensure!(
                    text.iter().all(u8::is_ascii_whitespace),
                    "Unexpected text outside <project>"
                ),
                _ => {}
            }
        }
        match event {
            Event::Start(element) => {
                let name = element.local_name();
                if name.as_ref() == b"module"
                    && elements == [b"project".to_vec(), b"modules".to_vec()]
                {
                    let value = reader.read_text(element.name())?.xml10_content()?;
                    let value = quick_xml::escape::unescape(value.trim())?.into_owned();
                    if !value.is_empty() {
                        modules.push(value);
                    }
                } else {
                    elements.push(name.as_ref().to_vec());
                }
            }
            Event::End(_) => {
                elements.pop();
            }
            Event::DocType(_) => anyhow::bail!("DOCTYPE is not supported in project inspection"),
            Event::Eof => {
                anyhow::ensure!(
                    saw_project && elements.is_empty(),
                    "Incomplete Maven project XML"
                );
                break;
            }
            _ => {}
        }
    }
    Ok(modules)
}

fn node_workspace_patterns(text: &str) -> Result<Vec<String>> {
    let manifest: serde_json::Value = serde_json::from_str(text)?;
    let workspaces = &manifest["workspaces"];
    Ok(workspaces
        .as_array()
        .or_else(|| workspaces["packages"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_aggregation_does_not_confuse_parents_profiles_and_plugin_configuration() {
        let modules = maven_modules(r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
            <parent><relativePath>../parent</relativePath></parent>
            <modules><module>common</module><module>app</module><module>a&amp;b</module></modules>
            <profiles><profile><modules><module>optional</module></modules></profile></profiles>
            <build><plugins><plugin><configuration><modules><module>not-a-project</module></modules></configuration></plugin></plugins></build>
        </project>"#).unwrap();
        assert_eq!(modules, ["common", "app", "a&b"]);
        assert!(maven_modules("<project><modules></project>").is_err());
        assert!(maven_modules("<!DOCTYPE project><project/>").is_err());
        assert!(maven_modules("<project><modules>").is_err());
        assert!(maven_modules("").is_err());
        assert!(maven_modules("<project/><project/>").is_err());
    }

    #[test]
    fn node_supports_array_and_object_workspaces() {
        assert_eq!(
            node_workspace_patterns(r#"{"workspaces":["apps/*","packages/*"]}"#).unwrap(),
            ["apps/*", "packages/*"]
        );
        assert_eq!(
            node_workspace_patterns(r#"{"workspaces":{"packages":["apps/*"]}}"#).unwrap(),
            ["apps/*"]
        );
    }

    #[gpui::test]
    async fn pnpm_workspace_exclusions_preserve_independent_packages(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.background_executor.clone());
        fs.insert_tree("/workspace", serde_json::json!({
            "package.json":"{}", "pnpm-workspace.yaml":"packages:\n  - 'apps/*'\n  - '!apps/excluded'\n",
            "apps":{"web":{"package.json":"{}"},"excluded":{"package.json":"{}"}}
        })).await;
        let detected = ["", "apps/web", "apps/excluded"]
            .into_iter()
            .map(|path| DetectedProject {
                worktree_id: crate::WorktreeId::from_usize(1),
                path: RelPath::from_unix_str(path).unwrap().into(),
                kinds: vec![ProjectKind::Node],
            })
            .collect();
        let fs: Arc<dyn Fs> = fs;
        let groups = group_projects(&fs, Path::new("/workspace"), detected).await;
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].modules.len(), 1);
        assert_eq!(groups[0].modules[0].path.as_unix_str(), "apps/web");
        assert_eq!(groups[1].root.path.as_unix_str(), "apps/excluded");
    }

    #[gpui::test]
    async fn declared_modules_group_but_independent_nested_builds_remain_visible(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = fs::FakeFs::new(cx.background_executor.clone());
        fs.insert_tree("/workspace", serde_json::json!({
            "pom.xml":"<project><modules><module>common</module><module>app</module></modules></project>",
            "common":{"pom.xml":"<project/>"},
            "app":{"pom.xml":"<project/>"},
            "independent":{"pom.xml":"<project><parent><relativePath>../pom.xml</relativePath></parent></project>"}
        })).await;
        let detected = ["", "common", "app", "independent"]
            .into_iter()
            .map(|path| DetectedProject {
                worktree_id: crate::WorktreeId::from_usize(1),
                path: RelPath::from_unix_str(path).unwrap().into(),
                kinds: vec![ProjectKind::Maven],
            })
            .collect();
        let fs: Arc<dyn Fs> = fs;
        let groups = group_projects(&fs, Path::new("/workspace"), detected).await;
        assert_eq!(groups.len(), 2);
        let root = groups
            .iter()
            .find(|group| group.root.path.is_empty())
            .unwrap();
        assert_eq!(root.modules.len(), 2);
        assert!(root.issues.is_empty());
        assert_eq!(groups[1].root.path.as_unix_str(), "independent");
    }
}
