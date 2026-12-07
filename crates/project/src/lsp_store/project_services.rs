use super::*;
use crate::development_environment::{DetectedProject, ProjectKind};
use crate::development_project::DevelopmentProject;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProjectServiceKind {
    Maven,
    Gradle,
    TypeScript,
    JavaScript,
    Vue,
    Python,
    Go,
}

impl ProjectServiceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Maven | Self::Gradle => "Java",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Vue => "Vue",
            Self::Python => "Python",
            Self::Go => "Go",
        }
    }

    fn language(self) -> &'static str {
        match self {
            Self::Vue => "Vue.js",
            other => other.label(),
        }
    }

    pub fn extension_id(self) -> Option<&'static str> {
        match self {
            Self::Maven | Self::Gradle => Some("java"),
            Self::Vue => Some("vue"),
            _ => None,
        }
    }

    pub fn matches_server(self, name: &LanguageServerName) -> bool {
        let name = name.0.as_ref();
        match self {
            Self::Maven | Self::Gradle => name == "jdtls",
            Self::TypeScript | Self::JavaScript => {
                matches!(name, "vtsls" | "typescript-language-server")
            }
            Self::Vue => name == crate::service_resources::VUE_LANGUAGE_SERVER_NAME,
            Self::Python => matches!(
                name,
                "basedpyright" | "pyright" | "pylsp" | "pyrefly" | "ty"
            ),
            Self::Go => name == "gopls",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectServiceTarget {
    pub root: ProjectPath,
    pub kind: ProjectServiceKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProjectServiceStatus {
    #[default]
    Detected,
    Preparing,
    Available,
    Sleeping,
    Disabled,
    MissingSupport,
    Failed(String),
}

#[derive(Default)]
pub(super) struct ProjectService {
    pub(super) status: ProjectServiceStatus,
    pub(super) language: Option<Arc<Language>>,
    pub(super) server: Option<LanguageServerId>,
    pub(super) recovery: Option<LanguageServerSeed>,
}

#[derive(Default)]
pub(super) struct ProjectServices {
    pub(super) targets: BTreeMap<ProjectServiceTarget, ProjectService>,
    job: Option<(ProjectServiceTarget, Task<()>)>,
    retries: BTreeSet<ProjectServiceTarget>,
}

impl ProjectServices {
    pub(super) fn cancel(&mut self) {
        if let Some((target, _)) = self.job.take()
            && let Some(service) = self.targets.get_mut(&target)
        {
            service.status = ProjectServiceStatus::Disabled;
        }
        self.retries.clear();
    }
}

pub struct ProjectServicesChanged;
impl EventEmitter<ProjectServicesChanged> for LspStore {}

pub(super) fn project_service_manifest(path: &RelPath) -> bool {
    path.file_name().is_some_and(|name| {
        matches!(
            name,
            "pom.xml"
                | "build.gradle"
                | "build.gradle.kts"
                | "settings.gradle"
                | "settings.gradle.kts"
                | "package.json"
                | "pnpm-workspace.yaml"
                | "tsconfig.json"
                | "jsconfig.json"
                | "pyproject.toml"
                | "setup.py"
                | "requirements.txt"
                | "environment.yml"
                | "environment.yaml"
                | "go.mod"
                | "go.work"
        ) || name.ends_with(".vue")
    })
}

#[derive(Default)]
struct WebProject {
    typescript: bool,
    vue: bool,
}

pub(super) async fn detect_service_targets(
    snapshot: &worktree::Snapshot,
    fs: &Arc<dyn Fs>,
    directory: &Path,
    detected: &[DetectedProject],
    maven: &[DevelopmentProject],
) -> BTreeSet<ProjectServiceTarget> {
    let worktree_id = snapshot.id();
    let mut targets = BTreeSet::new();
    let target = |path: Arc<RelPath>, kind| ProjectServiceTarget {
        root: ProjectPath { worktree_id, path },
        kind,
    };
    for build in maven {
        targets.insert(target(build.root.path.clone(), ProjectServiceKind::Maven));
    }

    let mut web_projects = BTreeMap::<Arc<RelPath>, WebProject>::new();
    for project in detected {
        for kind in &project.kinds {
            let service = match kind {
                ProjectKind::Maven => continue,
                ProjectKind::Gradle if project.kinds.contains(&ProjectKind::Maven) => continue,
                ProjectKind::Gradle => ProjectServiceKind::Gradle,
                ProjectKind::Python => ProjectServiceKind::Python,
                ProjectKind::Go => ProjectServiceKind::Go,
                ProjectKind::Node => {
                    let package = directory
                        .join(project.path.as_std_path())
                        .join("package.json");
                    let metadata = fs
                        .load(&package)
                        .await
                        .ok()
                        .and_then(|text| serde_json::from_slice::<Value>(text.as_bytes()).ok());
                    let declares = |dependency| {
                        metadata.as_ref().is_some_and(|package| {
                            [
                                "dependencies",
                                "devDependencies",
                                "peerDependencies",
                                "optionalDependencies",
                            ]
                            .iter()
                            .any(|section| {
                                package
                                    .get(section)
                                    .and_then(|value| value.get(dependency))
                                    .is_some()
                            })
                        })
                    };
                    web_projects.insert(
                        project.path.clone(),
                        WebProject {
                            typescript: declares("typescript"),
                            vue: declares("vue"),
                        },
                    );
                    continue;
                }
            };
            targets.insert(target(project.path.clone(), service));
        }
    }

    for entry in snapshot.files(false, 0) {
        let path = entry.path.as_unix_str();
        if path.split('/').any(|part| {
            matches!(
                part,
                "node_modules" | ".git" | ".yarn" | ".venv" | "venv" | "target" | "dist" | ".cache"
            )
        }) {
            continue;
        }
        let Some(name) = entry.path.file_name() else {
            continue;
        };
        let is_config = matches!(name, "tsconfig.json" | "jsconfig.json");
        let vue = name.ends_with(".vue");
        let typescript = name == "tsconfig.json"
            || name.ends_with(".ts")
            || name.ends_with(".tsx")
            || name.ends_with(".mts")
            || name.ends_with(".cts");
        if !(is_config || vue || typescript) {
            continue;
        }
        let parent = entry.path.parent().unwrap_or(RelPath::empty());
        let mut directory = Some(parent);
        while let Some(path) = directory {
            if let Some(project) = web_projects.get_mut(path) {
                project.vue |= vue;
                project.typescript |= typescript;
                break;
            }
            directory = path.parent();
        }
        if directory.is_none() && is_config {
            web_projects
                .entry(Arc::from(parent))
                .or_default()
                .typescript |= typescript;
        }
    }
    for (path, project) in web_projects {
        if project.vue {
            targets.insert(target(path.clone(), ProjectServiceKind::Vue));
        }
        let kind = if project.typescript || project.vue {
            ProjectServiceKind::TypeScript
        } else {
            ProjectServiceKind::JavaScript
        };
        targets.insert(target(path, kind));
    }
    targets
}

impl LspStore {
    pub fn project_service_statuses(
        &self,
        worktree_id: WorktreeId,
    ) -> Vec<(ProjectServiceTarget, ProjectServiceStatus)> {
        let Some(local) = self.as_local() else {
            return Vec::new();
        };
        local
            .project_services
            .targets
            .iter()
            .filter(|(target, _)| target.root.worktree_id == worktree_id)
            .map(|(target, service)| {
                let status = match service
                    .server
                    .and_then(|id| local.language_servers.get(&id))
                {
                    Some(LanguageServerState::Running { server, .. }) if server.is_connected() => {
                        ProjectServiceStatus::Available
                    }
                    Some(LanguageServerState::Starting { .. }) => ProjectServiceStatus::Preparing,
                    _ if service.status == ProjectServiceStatus::Available => {
                        ProjectServiceStatus::Sleeping
                    }
                    _ => service.status.clone(),
                };
                (target.clone(), status)
            })
            .collect()
    }

    pub fn gradle_import_disabled(&self, target: &ProjectServiceTarget) -> bool {
        target.kind == ProjectServiceKind::Gradle
            && self
                .as_local()
                .and_then(|local| local.project_services.targets.get(target))
                .and_then(|service| service.server)
                .and_then(|id| self.language_server_for_id(id))
                .and_then(|server| {
                    server
                        .configuration()
                        .pointer("/java/import/gradle/enabled")
                        .and_then(Value::as_bool)
                })
                == Some(false)
    }

    pub(super) fn update_project_service_catalog(
        &mut self,
        worktree_id: WorktreeId,
        targets: BTreeSet<ProjectServiceTarget>,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let previous = local.project_services.targets.len();
        local
            .project_services
            .targets
            .retain(|target, _| target.root.worktree_id != worktree_id || targets.contains(target));
        let removed = previous != local.project_services.targets.len();
        if removed {
            let services = &mut local.project_services;
            services
                .retries
                .retain(|target| services.targets.contains_key(target));
            if services
                .job
                .as_ref()
                .is_some_and(|(target, _)| !services.targets.contains_key(target))
            {
                services.job.take();
            }
        }
        let mut changed = removed;
        for target in targets {
            if let btree_map::Entry::Vacant(entry) = local.project_services.targets.entry(target) {
                entry.insert(ProjectService::default());
                changed = true;
            }
        }
        if removed {
            self.request_workspace_config_refresh();
        }
        if changed {
            cx.emit(ProjectServicesChanged);
        }
        self.prepare_next_project_service(cx);
    }

    pub(super) fn project_services_allowed(&self, root: &ProjectPath, cx: &mut App) -> bool {
        let Some(local) = self.as_local() else {
            return false;
        };
        !local.services_suspended
            && ProjectSettings::get(Some(root.into()), cx)
                .project_environment
                .smart_mode
                .unwrap_or(local.auto_start_language_servers)
            && TrustedWorktrees::try_get_global(cx).is_none_or(|trusted| {
                trusted.update(cx, |trusted, cx| {
                    trusted.can_trust(&local.worktree_store, root.worktree_id, cx)
                })
            })
    }

    pub fn retry_project_service(&mut self, target: ProjectServiceTarget, cx: &mut Context<Self>) {
        if !self.project_services_allowed(&target.root, cx) {
            return;
        }
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let Some(service) = local.project_services.targets.get_mut(&target) else {
            return;
        };
        if service.status == ProjectServiceStatus::Preparing {
            return;
        }
        service.status = ProjectServiceStatus::Detected;
        local.project_services.retries.insert(target);
        self.prepare_next_project_service(cx);
    }

    pub fn retry_project_services_for_server(
        &mut self,
        worktree_id: WorktreeId,
        name: &LanguageServerName,
        cx: &mut Context<Self>,
    ) -> bool {
        let targets = self
            .project_service_statuses(worktree_id)
            .into_iter()
            .filter(|(target, status)| {
                target.kind.matches_server(name)
                    && matches!(
                        status,
                        ProjectServiceStatus::Failed(_) | ProjectServiceStatus::Sleeping
                    )
            })
            .map(|(target, _)| target)
            .collect::<Vec<_>>();
        let found = !targets.is_empty();
        for target in targets {
            self.retry_project_service(target, cx);
        }
        found
    }

    pub(super) fn project_service_policy_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(local) = self.as_local_mut() {
            for service in local.project_services.targets.values_mut() {
                if matches!(
                    service.status,
                    ProjectServiceStatus::Disabled | ProjectServiceStatus::MissingSupport
                ) {
                    service.status = ProjectServiceStatus::Detected;
                }
            }
        }
        self.prepare_next_project_service(cx);
    }

    pub(super) fn project_service_registry_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(local) = self.as_local_mut() {
            for (target, service) in &mut local.project_services.targets {
                if service.status == ProjectServiceStatus::MissingSupport
                    && local
                        .languages
                        .lsp_adapters(&LanguageName::new_static(target.kind.language()))
                        .iter()
                        .any(|adapter| target.kind.matches_server(&adapter.name))
                {
                    service.status = ProjectServiceStatus::Detected;
                }
            }
        }
        self.prepare_next_project_service(cx);
    }

    pub(super) fn project_service_groups_changed(
        &mut self,
        group: crate::service_resources::ServiceGroup,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(local) = self.as_local_mut() {
            for (target, service) in &mut local.project_services.targets {
                if group.servers().iter().any(|name| {
                    target
                        .kind
                        .matches_server(&LanguageServerName::new_static(name))
                }) {
                    if enabled && service.status != ProjectServiceStatus::Preparing {
                        service.status = ProjectServiceStatus::Detected;
                    } else if !enabled {
                        service.status = ProjectServiceStatus::Disabled;
                        service.server = None;
                    }
                }
            }
        }
        cx.emit(ProjectServicesChanged);
        self.prepare_next_project_service(cx);
    }

    pub(super) fn restart_project_services(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        local.project_services.job.take();
        let mut servers = BTreeSet::new();
        for service in local.project_services.targets.values_mut() {
            service.status = ProjectServiceStatus::Detected;
            if let Some(id) = service.server.take() {
                servers.insert(id);
            }
        }
        local.lsp_tree.remove_nodes(&servers);
        for id in servers {
            self.stop_local_language_server(id, cx).detach();
        }
        self.prepare_next_project_service(cx);
    }

    pub(super) fn active_prepared_project_services(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(ProjectServiceTarget, Arc<Language>)> {
        let Some(local) = self.as_local() else {
            return Vec::new();
        };
        let projects = local
            .project_services
            .targets
            .iter()
            .filter_map(|(target, service)| {
                let server = service.server?;
                local.language_servers.contains_key(&server).then_some(())?;
                Some((target.clone(), service.language.as_ref()?.clone()))
            })
            .collect::<Vec<_>>();
        let mut enabled = Vec::new();
        for (target, language) in projects {
            if self.project_services_allowed(&target.root, cx) {
                enabled.push((target, language));
            } else if let Some(service) = self
                .as_local_mut()
                .and_then(|local| local.project_services.targets.get_mut(&target))
            {
                service.server = None;
                service.status = ProjectServiceStatus::Disabled;
            }
        }
        enabled
    }

    pub(super) fn project_service_connected(
        &mut self,
        id: LanguageServerId,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let mut maven = Vec::new();
        let mut changed = false;
        for (target, service) in &mut local.project_services.targets {
            if service.server == Some(id) {
                changed = true;
                service.status = ProjectServiceStatus::Available;
                service.recovery = None;
                if target.kind == ProjectServiceKind::Maven {
                    maven.push(target.root.clone());
                }
            }
        }
        for root in maven {
            self.prepare_initial_maven_model(root, cx);
        }
        if changed {
            cx.emit(ProjectServicesChanged);
        }
    }

    pub(super) fn forget_project_services(&mut self, worktree_id: WorktreeId) {
        if let Some(local) = self.as_local_mut() {
            let services = &mut local.project_services;
            services
                .targets
                .retain(|target, _| target.root.worktree_id != worktree_id);
            services
                .retries
                .retain(|target| target.root.worktree_id != worktree_id);
            if services
                .job
                .as_ref()
                .is_some_and(|(target, _)| target.root.worktree_id == worktree_id)
            {
                services.job.take();
            }
        }
    }

    pub(super) fn prepare_next_project_service(&mut self, cx: &mut Context<Self>) {
        let Some(local) = self.as_local() else {
            return;
        };
        if local.project_services.job.is_some() || local.services_suspended {
            return;
        }
        let candidates = local
            .project_services
            .targets
            .iter()
            .filter(|(_, service)| service.status == ProjectServiceStatus::Detected)
            .map(|(target, _)| target.clone())
            .collect::<Vec<_>>();
        let Some(target) = candidates.into_iter().find(|target| {
            (target.kind != ProjectServiceKind::Maven
                || !self.maven_sync_in_flight(target.root.worktree_id))
                && self.project_services_allowed(&target.root, cx)
        }) else {
            return;
        };
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let services = &mut local.project_services;
        let Some(service) = services.targets.get_mut(&target) else {
            return;
        };
        service.status = ProjectServiceStatus::Preparing;
        let mode = if services.retries.remove(&target) {
            LanguageServerStartMode::Explicit
        } else {
            LanguageServerStartMode::Automatic
        };
        let languages = local.languages.clone();
        let queued = target.clone();
        services.job = Some((
            target,
            cx.spawn(async move |store, cx| {
                let status = prepare_project_service(&store, &languages, &queued, mode, cx)
                    .await
                    .unwrap_or_else(|error| ProjectServiceStatus::Failed(format!("{error:#}")));
                store
                    .update(cx, |store, cx| {
                        store.finish_project_service(&queued, status, cx)
                    })
                    .log_err();
            }),
        ));
        cx.emit(ProjectServicesChanged);
    }

    fn finish_project_service(
        &mut self,
        target: &ProjectServiceTarget,
        status: ProjectServiceStatus,
        cx: &mut Context<Self>,
    ) {
        let allowed = self.project_services_allowed(&target.root, cx);
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let services = &mut local.project_services;
        if services
            .job
            .as_ref()
            .is_none_or(|(queued, _)| queued != target)
        {
            return;
        }
        services.job.take();
        let available = status == ProjectServiceStatus::Available;
        if let Some(service) = services.targets.get_mut(target) {
            service.status = if allowed && service.status != ProjectServiceStatus::Disabled {
                status
            } else {
                ProjectServiceStatus::Disabled
            };
            if available && allowed && target.kind == ProjectServiceKind::Maven {
                self.prepare_initial_maven_model(target.root.clone(), cx);
            }
        }
        cx.emit(ProjectServicesChanged);
        self.prepare_next_project_service(cx);
    }

    pub(super) fn wait_for_project_service(
        &mut self,
        server_id: LanguageServerId,
        cx: &mut Context<Self>,
    ) -> Task<Result<Arc<LanguageServer>>> {
        if let Some(server) = self.language_server_for_id(server_id) {
            return Task::ready(Ok(server));
        }
        let (sender, receiver) = oneshot::channel();
        let mut sender = Some(sender);
        let subscription = cx.subscribe(&cx.entity(), move |store, _, event, _| {
            let outcome = match event {
                LspStoreEvent::LanguageServerAdded(id, _, _) if *id == server_id => {
                    store.language_server_for_id(server_id)
                }
                LspStoreEvent::LanguageServerRemoved(id) if *id == server_id => None,
                _ => return,
            };
            if let Some(sender) = sender.take() {
                sender.send(outcome).ok();
            }
        });
        cx.spawn(async move |_, _| {
            let _subscription = subscription;
            receiver
                .await?
                .context("Language service failed to start. See the language server log.")
        })
    }
}

impl LocalLspStore {
    pub(super) fn start_project_service_node(
        &mut self,
        worktree: &Entity<Worktree>,
        node: &LanguageServerTreeNode,
        language: &LanguageName,
        mode: LanguageServerStartMode,
        cx: &mut App,
    ) -> Option<LanguageServerId> {
        if self.language_server_start_overrides.get(&node.name()?) == Some(&false) {
            return None;
        }
        node.server_id_or_init(|disposition| {
            let delegate = LocalLspAdapterDelegate::from_local_lsp(self, worktree, cx);
            let id = self.get_or_insert_language_server(
                worktree,
                delegate,
                disposition,
                language,
                mode,
                cx,
            )?;
            if let Some(state) = self.language_servers.get(&id)
                && let Some(uri) = workspace_folder_uri(worktree.read(cx), &disposition.path.path)
            {
                state.add_workspace_folder(uri);
            }
            Some(id)
        })
    }
}

async fn prepare_project_service(
    store: &WeakEntity<LspStore>,
    languages: &Arc<LanguageRegistry>,
    target: &ProjectServiceTarget,
    mode: LanguageServerStartMode,
    cx: &mut AsyncApp,
) -> Result<ProjectServiceStatus> {
    if languages
        .available_language_for_name(target.kind.language())
        .is_none()
    {
        return Ok(ProjectServiceStatus::MissingSupport);
    }
    let language = languages.language_for_name(target.kind.language()).await?;
    if target.kind == ProjectServiceKind::Python && language.toolchain_lister().is_some() {
        prepare_python_environment(store, target, &language, cx).await?;
    }
    let operation = store.update(cx, |store, cx| {
        if !store.project_services_allowed(&target.root, cx) {
            return None;
        }
        let local = store.as_local_mut()?;
        let worktree = local
            .worktree_store
            .read(cx)
            .worktree_for_id(target.root.worktree_id, cx)?;
        if !local.project_services.targets.contains_key(target) {
            return None;
        }
        let manifest: Arc<dyn ManifestDelegate> =
            Arc::new(ManifestQueryDelegate::new(worktree.read(cx).snapshot()));
        let node = local
            .lsp_tree
            .walk(
                target.root.clone(),
                language.name(),
                language.manifest(),
                &manifest,
                cx,
            )
            .find(|node| {
                node.name()
                    .is_some_and(|name| target.kind.matches_server(&name))
            })?;
        let id = local.start_project_service_node(&worktree, &node, &language.name(), mode, cx)?;
        if let Some(service) = local.project_services.targets.get_mut(target) {
            service.language = Some(language);
            service.server = Some(id);
        }
        Some(store.wait_for_project_service(id, cx))
    })?;
    if let Some(operation) = operation {
        operation.await?;
        Ok(ProjectServiceStatus::Available)
    } else if languages
        .lsp_adapters(&LanguageName::new_static(target.kind.language()))
        .iter()
        .any(|adapter| target.kind.matches_server(&adapter.name))
    {
        Ok(ProjectServiceStatus::Disabled)
    } else {
        Ok(ProjectServiceStatus::MissingSupport)
    }
}

async fn prepare_python_environment(
    store: &WeakEntity<LspStore>,
    target: &ProjectServiceTarget,
    language: &Language,
    cx: &mut AsyncApp,
) -> Result<()> {
    let language_name = language.name();
    let candidates = store.update(cx, |store, cx| {
        if !store.project_services_allowed(&target.root, cx) {
            return None;
        }
        let local = store.as_local()?;
        let toolchains = local.toolchain_store.clone();
        if crate::development_environment::runtime_override(
            target.root.worktree_id,
            &target.root.path,
            language_name.as_ref(),
            cx,
        )
        .is_some()
            || toolchains
                .read(cx)
                .active_toolchain(
                    target.root.worktree_id,
                    &target.root.path,
                    language_name.clone(),
                    cx,
                )
                .is_some()
        {
            return None;
        }
        Some(toolchains.update(cx, |toolchains, cx| {
            toolchains.list_toolchains(target.root.clone(), language_name.clone(), cx)
        }))
    })?;
    let Some(candidates) = candidates else {
        return Ok(());
    };
    let Some((list, path)) = candidates.await else {
        return Ok(());
    };
    let Some(interpreter) = list.toolchains.into_iter().next() else {
        return Ok(());
    };
    let activation = store.update(cx, |store, cx| {
        if !store.project_services_allowed(&target.root, cx) {
            return None;
        }
        let local = store.as_local()?;
        let toolchains = local.toolchain_store.clone();
        if !local.project_services.targets.contains_key(target)
            || crate::development_environment::runtime_override(
                target.root.worktree_id,
                &path,
                language_name.as_ref(),
                cx,
            )
            .is_some()
            || toolchains
                .read(cx)
                .active_toolchain(target.root.worktree_id, &path, language_name, cx)
                .is_some()
        {
            return None;
        }
        Some(toolchains.update(cx, |toolchains, cx| {
            toolchains.activate_toolchain(
                ProjectPath {
                    worktree_id: target.root.worktree_id,
                    path,
                },
                interpreter,
                cx,
            )
        }))
    })?;
    if let Some(activation) = activation {
        activation
            .await
            .context("Could not select the Python project interpreter")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use serde_json::json;

    #[gpui::test]
    async fn project_service_waits_for_trust_and_reuses_the_server_on_open(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            let mut settings = SettingsStore::test(cx);
            settings
                .set_user_settings(
                    r#"{"session":{"trust_all_worktrees":false},"global_lsp_settings":{"auto_start":true}}"#,
                    cx,
                )
                .unwrap();
            cx.set_global(settings);
            release_channel::init(Version::new(0, 0, 0), cx);
            crate::trusted_worktrees::init(Default::default(), cx);
        });
        let directory = PathBuf::from(util::path!("/go workspace"));
        let fs = fs::FakeFs::new(cx.executor());
        fs.insert_tree(
            &directory,
            json!({"go.mod":"module example.com/fixture\n","main.go":"package main\n\nfunc main() {}\n"}),
        )
        .await;
        let project = Project::test(fs, [directory.as_path()], cx).await;
        let (store, registry, worktree_store, worktree) = project.read_with(cx, |project, cx| {
            (
                project.lsp_store(),
                project.languages().clone(),
                project.worktree_store(),
                project.visible_worktrees(cx).next().unwrap(),
            )
        });
        let id = worktree.read_with(cx, |worktree, _| worktree.id());
        registry.add(Arc::new(Language::new(
            language::LanguageConfig {
                name: "Go".into(),
                matcher: language::LanguageMatcher {
                    path_suffixes: vec!["go".into()],
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            },
            None,
        )));
        let mut servers = registry.register_fake_lsp(
            "Go",
            language::FakeLspAdapter {
                name: "gopls",
                ..Default::default()
            },
        );
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(1200));
        cx.run_until_parked();
        assert_eq!(
            store.read_with(cx, |store, _| store.project_service_statuses(id)),
            [(
                ProjectServiceTarget {
                    root: ProjectPath::root_path(id),
                    kind: ProjectServiceKind::Go
                },
                ProjectServiceStatus::Detected,
            )]
        );
        assert_eq!(
            store.read_with(cx, |store, _| store.language_server_statuses().count()),
            0
        );
        cx.update(|cx| {
            TrustedWorktrees::try_get_global(cx)
                .unwrap()
                .update(cx, |trust, cx| {
                    trust.trust(
                        &worktree_store,
                        HashSet::from_iter([PathTrust::Worktree(id)]),
                        cx,
                    );
                });
        });
        cx.run_until_parked();
        let server = servers
            .next()
            .await
            .expect("trusted project should start gopls");
        let server_id = server.server.server_id();
        assert_eq!(
            store.read_with(cx, |store, _| store
                .language_service_document_count(server_id)),
            0,
        );
        let document = project
            .update(cx, |project, cx| {
                project.open_local_buffer(directory.join("main.go"), cx)
            })
            .await
            .unwrap();
        let _registration = project.update(cx, |project, cx| {
            project.register_buffer_with_language_servers(&document, cx)
        });
        cx.run_until_parked();
        assert_eq!(
            store.read_with(cx, |store, _| store
                .language_server_statuses()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()),
            [server_id],
        );
        assert_eq!(
            store.read_with(cx, |store, _| store
                .language_service_document_count(server_id)),
            1,
        );
    }
}
