use super::*;
use crate::development_environment::{ProjectKind, detected_projects};
use crate::development_project::{DevelopmentProject, group_projects};

const JDTLS: LanguageServerName = LanguageServerName::new_static("jdtls");

pub struct MavenProjectsChanged;
impl EventEmitter<MavenProjectsChanged> for LspStore {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MavenSyncStatus {
    #[default]
    Detected,
    NeedsSync,
    Syncing,
    Requested,
    ModelReported,
    Failed(String),
}

#[derive(Default)]
struct MavenBuild {
    directories: Vec<Arc<RelPath>>,
    inspection_error: Option<String>,
    status: MavenSyncStatus,
    task: Option<Task<()>>,
    changed_during_sync: bool,
    model_server: Option<LanguageServerId>,
    reported_directories: BTreeSet<Arc<RelPath>>,
}

#[derive(Default)]
pub(super) struct MavenWorktree {
    builds: BTreeMap<Arc<RelPath>, MavenBuild>,
    changed_directories: BTreeSet<Arc<RelPath>>,
    retries: BTreeSet<Arc<RelPath>>,
    scan: Option<Task<()>>,
}

pub(super) struct JavaProjectEvent;
impl lsp::notification::Notification for JavaProjectEvent {
    type Params = Value;
    const METHOD: &'static str = "language/eventNotification";
}

impl LspStore {
    pub fn maven_projects(
        &self,
        id: WorktreeId,
    ) -> impl Iterator<Item = (&Arc<RelPath>, &MavenSyncStatus)> {
        self.as_local()
            .and_then(|local| local.maven_worktrees.get(&id))
            .into_iter()
            .flat_map(|tree| {
                tree.builds
                    .iter()
                    .map(|(path, build)| (path, &build.status))
            })
    }

    pub(super) fn java_project_event(
        &mut self,
        server: LanguageServerId,
        event: Value,
        cx: &mut Context<Self>,
    ) {
        // JDT LS sends one directory URI for ClasspathUpdated and an array for ProjectsImported.
        let uris: Vec<Uri> = match event["eventType"].as_u64() {
            Some(100) => serde_json::from_value(event["data"].clone())
                .map(|uri| vec![uri])
                .unwrap_or_default(),
            Some(200) => serde_json::from_value(event["data"].clone()).unwrap_or_default(),
            _ => return,
        };
        let confirmed: HashSet<_> = uris
            .iter()
            .filter_map(|uri| uri.to_file_path().ok())
            .map(|path| maven_path_key(&path))
            .collect();
        if confirmed.is_empty() {
            return;
        }
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let mut changed = false;
        for (seed, running) in &local.language_server_ids {
            if running.id != server {
                continue;
            }
            let Some(tree) = local.maven_worktrees.get_mut(&seed.worktree_id) else {
                continue;
            };
            let Some(worktree) = local
                .worktree_store
                .read(cx)
                .worktree_for_id(seed.worktree_id, cx)
            else {
                continue;
            };
            for build in tree.builds.values_mut() {
                if !matches!(
                    build.status,
                    MavenSyncStatus::Detected
                        | MavenSyncStatus::Requested
                        | MavenSyncStatus::Syncing
                ) || build.changed_during_sync
                {
                    continue;
                }
                if build.model_server.is_some_and(|id| id != server) {
                    continue;
                }
                for directory in &build.directories {
                    if confirmed.contains(&maven_path_key(&worktree.read(cx).absolutize(directory)))
                    {
                        build.model_server = Some(server);
                        build.reported_directories.insert(directory.clone());
                    }
                }
                if build.reported_directories.len() == build.directories.len()
                    && build.task.is_none()
                {
                    build.status = MavenSyncStatus::ModelReported;
                    changed = true;
                }
            }
        }
        if changed {
            cx.emit(MavenProjectsChanged);
        }
    }

    pub fn maven_model_problem(&self, root: &ProjectPath) -> Option<String> {
        let local = self.as_local()?;
        let build = local
            .maven_worktrees
            .get(&root.worktree_id)?
            .builds
            .get(&root.path)?;
        let diagnostics = local.diagnostics.get(&root.worktree_id)?;
        build.directories.iter().find_map(|dir| {
            let pom = dir.join(RelPath::from_unix_str("pom.xml").ok()?);
            let entry = diagnostics
                .get(&*pom)?
                .iter()
                .flat_map(|(_, entries)| entries)
                .find(|entry| entry.diagnostic.severity == DiagnosticSeverity::ERROR)?;
            Some(format!(
                "{}: {}",
                pom.as_unix_str(),
                entry.diagnostic.message.as_str()
            ))
        })
    }

    pub fn discover_maven_projects(&mut self, tree: &Entity<Worktree>, cx: &mut Context<Self>) {
        if tree.read(cx).is_visible()
            && tree.read(cx).is_local()
            && self
                .as_local()
                .is_some_and(|local| !local.maven_worktrees.contains_key(&tree.read(cx).id()))
        {
            self.schedule_maven_scan(tree, cx);
        }
    }

    pub(super) fn maven_manifests_changed(
        &mut self,
        tree: &Entity<Worktree>,
        changes: &[(Arc<RelPath>, ProjectEntryId, PathChange)],
        cx: &mut Context<Self>,
    ) {
        let worktree = tree.read(cx);
        if !worktree.is_visible() {
            return;
        }
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let mut rescan = false;
        for (path, _, change) in changes {
            if path.file_name() != Some("pom.xml")
                || worktree
                    .entry_for_path(path)
                    .is_some_and(|entry| entry.is_ignored)
            {
                continue;
            }
            rescan = true;
            if *change != PathChange::Loaded {
                let tree = local.maven_worktrees.entry(worktree.id()).or_default();
                tree.changed_directories.insert(
                    path.parent()
                        .map(Arc::from)
                        .unwrap_or_else(RelPath::empty_arc),
                );
            }
        }
        if rescan {
            self.schedule_maven_scan(tree, cx);
        }
    }

    fn schedule_maven_scan(&mut self, tree: &Entity<Worktree>, cx: &mut Context<Self>) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let snapshot = tree.read(cx).snapshot();
        let id = snapshot.id();
        let directory = tree.read(cx).abs_path();
        let fs = local.fs.clone();
        // Replacing the scan cancels the old snapshot, retaining all paths changed during the debounce.
        local.maven_worktrees.entry(id).or_default().scan =
            Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                let builds = cx
                    .background_spawn(async move {
                        let detected = detected_projects(&snapshot)
                            .into_iter()
                            .filter_map(|mut project| {
                                project.kinds.retain(|kind| *kind == ProjectKind::Maven);
                                (!project.kinds.is_empty()).then_some(project)
                            })
                            .collect();
                        group_projects(&fs, &directory, detected).await
                    })
                    .await;
                this.update(cx, |store, cx| store.update_maven_catalog(id, builds, cx))
                    .ok();
            }));
    }

    fn update_maven_catalog(
        &mut self,
        id: WorktreeId,
        projects: Vec<DevelopmentProject>,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = self
            .as_local_mut()
            .and_then(|local| local.maven_worktrees.get_mut(&id))
        else {
            return;
        };
        let changes = mem::take(&mut tree.changed_directories);
        let retries = mem::take(&mut tree.retries);
        let mut previous = mem::take(&mut tree.builds);
        let mut reload = Vec::new();
        for project in projects {
            let root = project.root.path;
            let mut directories = vec![root.clone()];
            directories.extend(project.modules.into_iter().map(|module| module.path));
            let old = previous.remove(&root);
            let changed = directories.iter().any(|path| changes.contains(path))
                || old
                    .as_ref()
                    .is_some_and(|old| old.directories.iter().any(|path| changes.contains(path)));
            let mut build = old.unwrap_or_default();
            if changed || build.directories != directories {
                // Unchanged siblings may never get another ClasspathUpdated event from JDT LS.
                build
                    .reported_directories
                    .retain(|path| directories.contains(path) && !changes.contains(path));
            }
            build.directories = directories;
            build.inspection_error = project
                .issues
                .into_iter()
                .find(|issue| issue.starts_with("Cannot read Maven modules"));
            if let Some(error) = &build.inspection_error {
                build.task.take();
                build.changed_during_sync = false;
                build.status = MavenSyncStatus::Failed(error.clone());
            } else if changed || retries.contains(&root) {
                if build.task.is_some() {
                    build.changed_during_sync = true;
                } else {
                    build.status = MavenSyncStatus::NeedsSync;
                    reload.push(root.clone());
                }
            }
            tree.builds.insert(root, build);
        }
        cx.emit(MavenProjectsChanged);
        for root in reload {
            let path = ProjectPath {
                worktree_id: id,
                path: root,
            };
            if retries.contains(&path.path) {
                self.sync_maven_project(path, cx);
            } else {
                self.auto_sync_maven_project(path, cx);
            }
        }
    }

    fn auto_sync_maven_project(&mut self, root: ProjectPath, cx: &mut Context<Self>) {
        let settings = ProjectSettings::get(
            Some(SettingsLocation {
                worktree_id: root.worktree_id,
                path: &root.path,
            }),
            cx,
        );
        if settings.project_environment.maven_auto_sync.unwrap_or(true)
            && self.maven_sync_allowed(&root, cx)
        {
            self.start_maven_sync(root, LanguageServerStartMode::Automatic, cx);
        }
    }

    pub(super) fn clear_maven_server(&mut self, server: LanguageServerId) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        for build in local
            .maven_worktrees
            .values_mut()
            .flat_map(|tree| tree.builds.values_mut())
        {
            if build.model_server == Some(server) {
                build.reported_directories.clear();
                build.model_server = None;
                if matches!(
                    build.status,
                    MavenSyncStatus::Requested | MavenSyncStatus::ModelReported
                ) {
                    build.status = MavenSyncStatus::Detected;
                }
            }
        }
    }

    pub fn java_service_paused(&self) -> bool {
        self.as_local().is_some_and(|local| {
            local.services_suspended
                || local.language_server_start_overrides.get(&JDTLS) == Some(&false)
        })
    }

    fn maven_sync_allowed(&self, root: &ProjectPath, cx: &mut App) -> bool {
        let Some(local) = self.as_local() else {
            return false;
        };
        let location = SettingsLocation {
            worktree_id: root.worktree_id,
            path: &root.path,
        };
        let settings = ProjectSettings::get(Some(location), cx);
        !local.services_suspended
            && settings
                .project_environment
                .smart_mode
                .unwrap_or(local.auto_start_language_servers)
            && local.language_server_start_overrides.get(&JDTLS) != Some(&false)
            && TrustedWorktrees::try_get_global(cx).is_none_or(|trusted| {
                trusted.update(cx, |trusted, cx| {
                    trusted.can_trust(&local.worktree_store, root.worktree_id, cx)
                })
            })
    }

    pub fn sync_maven_project(&mut self, root: ProjectPath, cx: &mut Context<Self>) {
        if !self.maven_sync_allowed(&root, cx) {
            return;
        }
        let Some(local) = self.as_local_mut() else {
            return;
        };
        if let Some(tree) = local.maven_worktrees.get_mut(&root.worktree_id)
            && tree
                .builds
                .get(&root.path)
                .is_some_and(|build| build.inspection_error.is_some())
        {
            tree.retries.insert(root.path);
            if let Some(worktree) = local
                .worktree_store
                .read(cx)
                .worktree_for_id(root.worktree_id, cx)
            {
                self.schedule_maven_scan(&worktree, cx);
            }
            return;
        }
        self.start_maven_sync(root, LanguageServerStartMode::Explicit, cx);
    }

    fn start_maven_sync(
        &mut self,
        root: ProjectPath,
        mode: LanguageServerStartMode,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.as_local_mut() else {
            return;
        };
        let Some(build) = local
            .maven_worktrees
            .get_mut(&root.worktree_id)
            .and_then(|tree| tree.builds.get_mut(&root.path))
        else {
            return;
        };
        if build.task.is_some() || build.inspection_error.is_some() {
            return;
        }
        let directories = build.directories.clone();
        let languages = local.languages.clone();
        build.status = MavenSyncStatus::Syncing;
        build.task = Some(cx.spawn(async move |store, cx| {
            let result = synchronize_model(&store, &languages, &root, directories, mode, cx).await;
            store
                .update(cx, |store, cx| store.finish_maven_sync(root, result, cx))
                .ok();
        }));
        cx.emit(MavenProjectsChanged);
    }

    fn maven_build_mut(&mut self, root: &ProjectPath) -> Option<&mut MavenBuild> {
        self.as_local_mut()?
            .maven_worktrees
            .get_mut(&root.worktree_id)?
            .builds
            .get_mut(&root.path)
    }

    fn finish_maven_sync(&mut self, root: ProjectPath, result: Result<()>, cx: &mut Context<Self>) {
        let Some(build) = self.maven_build_mut(&root) else {
            return;
        };
        build.task.take();
        let changed = mem::take(&mut build.changed_during_sync);
        build.status = match result {
            _ if changed => MavenSyncStatus::NeedsSync,
            Ok(()) if build.model_server.is_none() => MavenSyncStatus::Detected,
            Ok(()) if build.reported_directories.len() == build.directories.len() => {
                MavenSyncStatus::ModelReported
            }
            Ok(()) => MavenSyncStatus::Requested,
            Err(error) => MavenSyncStatus::Failed(format!("{error:#}")),
        };
        cx.emit(MavenProjectsChanged);
        if changed {
            self.auto_sync_maven_project(root, cx);
        }
    }

    fn java_server_for_maven(
        &mut self,
        tree: &Entity<Worktree>,
        root: &ProjectPath,
        java: &Arc<Language>,
        mode: LanguageServerStartMode,
        cx: &mut Context<Self>,
    ) -> Result<Task<Result<Arc<LanguageServer>>>> {
        let local = self
            .as_local_mut()
            .context("Expected a local Java service")?;
        let manifest: Arc<dyn ManifestDelegate> =
            Arc::new(ManifestQueryDelegate::new(tree.read(cx).snapshot()));
        let node = local
            .lsp_tree
            .walk(root.clone(), java.name(), java.manifest(), &manifest, cx)
            .find(|node| node.name().as_ref() == Some(&JDTLS))
            .context("JDT LS is disabled or unavailable for this project")?;
        let id = node
            .server_id_or_init(|disposition| {
                let delegate = LocalLspAdapterDelegate::from_local_lsp(local, tree, cx);
                let id = local.get_or_insert_language_server(
                    tree,
                    delegate,
                    disposition,
                    &java.name(),
                    mode,
                    cx,
                )?;
                if let Some(state) = local.language_servers.get(&id)
                    && let Some(uri) = workspace_folder_uri(tree.read(cx), &disposition.path.path)
                {
                    state.add_workspace_folder(uri);
                }
                Some(id)
            })
            .context("Could not start the Java language service")?;
        anyhow::ensure!(
            local.language_servers.contains_key(&id),
            "Java service stopped during startup. Retry Maven sync."
        );
        if let Some(server) = self.language_server_for_id(id) {
            return Ok(Task::ready(Ok(server)));
        }
        let (tx, rx) = oneshot::channel();
        let mut tx = Some(tx);
        let subscription = cx.subscribe(&cx.entity(), move |store, _, event, _| {
            let outcome = match event {
                LspStoreEvent::LanguageServerAdded(server, _, _) if *server == id => {
                    store.language_server_for_id(id)
                }
                LspStoreEvent::LanguageServerRemoved(server) if *server == id => None,
                _ => return,
            };
            if let Some(tx) = tx.take() {
                tx.send(outcome).ok();
            }
        });
        Ok(cx.spawn(async move |_, _| {
            let _subscription = subscription;
            rx.await?
                .context("Java service failed to start. See Java service logs and retry.")
        }))
    }
}

async fn synchronize_model(
    store: &WeakEntity<LspStore>,
    languages: &Arc<LanguageRegistry>,
    root: &ProjectPath,
    directories: Vec<Arc<RelPath>>,
    mode: LanguageServerStartMode,
    cx: &mut AsyncApp,
) -> Result<()> {
    let java = languages
        .language_for_name("Java")
        .await
        .context("Enable the Java language extension to sync Maven projects")?;
    let (server_task, directories) = store.update(cx, |store, cx| {
        anyhow::ensure!(
            store.maven_sync_allowed(root, cx),
            "Project intelligence is disabled"
        );
        let tree = store
            .worktree_store
            .read(cx)
            .worktree_for_id(root.worktree_id, cx)
            .context("Project closed")?;
        let paths = directories
            .iter()
            .map(|path| tree.read(cx).absolutize(path))
            .collect::<Vec<_>>();
        let server = store.java_server_for_maven(&tree, root, &java, mode, cx)?;
        anyhow::Ok((server, paths))
    })??;
    let server = server_task.await?;
    let supports = |command: &str| {
        server
            .capabilities()
            .execute_command_provider
            .as_ref()
            .is_some_and(|provider| provider.commands.iter().any(|name| name == command))
    };
    anyhow::ensure!(
        supports("java.project.getAll") && supports("java.project.changeImportedProjects"),
        "This Java service does not support Maven project sync. Check the Java extension version."
    );
    // JDT LS accepts this command option as a JSON string after LSP4J decodes generic arguments.
    let current = java_command(
        &server,
        "java.project.getAll",
        vec![Value::String(r#"{"includeNonJava":true}"#.into())],
    )
    .await?;
    let current: Vec<Uri> =
        serde_json::from_value(current.context("Java did not report its project list")?)?;
    let (imports, updates) = maven_changes(&directories, &current)?;
    let arguments = vec![
        serde_json::to_value(imports)?,
        serde_json::to_value(updates)?,
        serde_json::json!([]),
    ];
    let request = store.update(cx, |store, cx| {
        anyhow::ensure!(
            store.maven_sync_allowed(root, cx)
                && store.language_server_for_id(server.server_id()).is_some(),
            "Java service stopped before synchronization"
        );
        let build = store
            .maven_build_mut(root)
            .context("Maven project closed")?;
        if build.model_server != Some(server.server_id())
            || build.reported_directories.len() == build.directories.len()
        {
            build.reported_directories.clear();
        }
        build.model_server = Some(server.server_id());
        anyhow::Ok(java_command(
            &server,
            "java.project.changeImportedProjects",
            arguments,
        ))
    })??;
    request.await?;
    Ok(())
}

fn java_command(
    server: &LanguageServer,
    command: &str,
    arguments: Vec<Value>,
) -> impl Future<Output = Result<Option<Value>>> + use<> {
    let request = server.request::<lsp::request::ExecuteCommand>(
        lsp::ExecuteCommandParams {
            command: command.to_owned(),
            arguments,
            ..Default::default()
        },
        Duration::from_secs(90),
    );
    async move { Ok(request.await.into_response()?) }
}

fn maven_path_key(path: &Path) -> PathBuf {
    util::paths::normalize_path(util::paths::SanitizedPath::new(path).as_path())
}

fn maven_changes(directories: &[PathBuf], imported: &[Uri]) -> Result<(Vec<Uri>, Vec<Uri>)> {
    let existing: HashSet<_> = imported
        .iter()
        .filter_map(|uri| uri.to_file_path().ok())
        .map(|path| maven_path_key(&path))
        .collect();
    let mut updates = Vec::new();
    for directory in directories {
        if existing.contains(&maven_path_key(directory)) {
            updates.push(file_path_to_lsp_url(directory)?);
        }
    }
    // m2e discovers the reactor hierarchy from the selected POMs. Sending only a new child's
    // POM can update its already-imported parent without importing the child itself.
    let imports = if updates.len() < directories.len() {
        directories
            .iter()
            .map(|directory| file_path_to_lsp_url(&directory.join("pom.xml")))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    Ok((imports, updates))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, UpdateGlobal};
    use serde_json::json;

    #[test]
    fn maven_sync_updates_known_modules_using_java_file_uris() {
        let root = PathBuf::from(util::path!("/reactor with spaces"));
        let module = root.join("api");
        let paths = [root, module];
        let client_uris: Vec<_> = paths
            .iter()
            .map(|p| file_path_to_lsp_url(p).unwrap())
            .collect();
        let java_uris: Vec<Uri> = client_uris
            .iter()
            .map(|uri| {
                serde_json::from_value(json!(uri.as_str().replacen("file://", "file:", 1))).unwrap()
            })
            .collect();
        let (imports, updates) = maven_changes(&paths, &java_uris).unwrap();
        assert!(imports.is_empty());
        assert_eq!(updates, client_uris);
    }

    #[gpui::test]
    async fn maven_sync_cold_start_is_scoped_and_coalesces_edits(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut settings = SettingsStore::test(cx);
            settings
                .set_user_settings(r#"{"project_environment":{"smart_mode":true}}"#, cx)
                .unwrap();
            cx.set_global(settings);
            release_channel::init(Version::new(0, 0, 0), cx);
        });
        let directory = PathBuf::from(util::path!("/maven workspace"));
        let root_pom = "<project><modules><module>service</module></modules></project>";
        let fs = fs::FakeFs::new(cx.executor());
        fs.insert_tree(
            &directory,
            json!({
                "pom.xml": root_pom,
                "service": {"pom.xml": "<project/>"},
                "other": {"pom.xml": "<project/>"}
            }),
        )
        .await;
        let project = Project::test(fs.clone(), [directory.as_path()], cx).await;
        let (store, languages, tree) = project.read_with(cx, |project, cx| {
            (
                project.lsp_store(),
                project.languages().clone(),
                project.visible_worktrees(cx).next().unwrap(),
            )
        });
        let root = ProjectPath::root_path(tree.read_with(cx, |tree, _| tree.id()));
        let expected_root = file_path_to_lsp_url(&directory).unwrap();
        let known = Arc::new(parking_lot::Mutex::new(json!([
            expected_root,
            file_path_to_lsp_url(&directory.join("other")).unwrap()
        ])));
        languages.add(Arc::new(Language::new(
            language::LanguageConfig {
                name: "Java".into(),
                ..Default::default()
            },
            None,
        )));
        let (sent, calls) = async_channel::unbounded();
        let mut servers = languages.register_fake_lsp(
            "Java",
            language::FakeLspAdapter {
                name: "jdtls",
                capabilities: lsp::ServerCapabilities {
                    execute_command_provider: Some(lsp::ExecuteCommandOptions {
                        commands: vec![
                            "java.project.getAll".into(),
                            "java.project.changeImportedProjects".into(),
                        ],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                initializer: Some(Box::new({
                    let known = known.clone();
                    move |server| {
                        let sent = sent.clone();
                        let known = known.clone();
                        server.set_request_handler::<lsp::request::ExecuteCommand, _, _>(
                            move |request, _| {
                                let sent = sent.clone();
                                let known = known.clone();
                                async move {
                                    if request.command == "java.project.getAll" {
                                        assert_eq!(
                                            request.arguments,
                                            [json!(r#"{"includeNonJava":true}"#)]
                                        );
                                        Ok(Some(known.lock().clone()))
                                    } else {
                                        sent.send(request.arguments).await?;
                                        Ok(None)
                                    }
                                }
                            },
                        );
                    }
                })),
                ..Default::default()
            },
        );
        store.update(cx, |store, cx| store.discover_maven_projects(&tree, cx));
        let settle = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(1200));
            cx.run_until_parked();
        };
        settle(cx);
        assert_eq!(
            store.read_with(cx, |store, _| store
                .maven_projects(root.worktree_id)
                .map(|(path, status)| (path.as_unix_str().to_owned(), status.clone()))
                .collect::<Vec<_>>()),
            [
                ("".into(), MavenSyncStatus::Detected),
                ("other".into(), MavenSyncStatus::Detected)
            ]
        );
        let status = |cx: &mut TestAppContext| {
            store.read_with(cx, |store, _| {
                store
                    .maven_projects(root.worktree_id)
                    .find(|(path, _)| *path == &root.path)
                    .unwrap()
                    .1
                    .clone()
            })
        };
        store.update(cx, |store, cx| {
            store.sync_maven_project(root.clone(), cx);
            store.sync_maven_project(root.clone(), cx);
        });
        cx.run_until_parked();
        assert_eq!(status(cx), MavenSyncStatus::Requested);
        let expected = vec![
            json!([
                file_path_to_lsp_url(&directory.join("pom.xml")).unwrap(),
                file_path_to_lsp_url(&directory.join("service/pom.xml")).unwrap()
            ]),
            json!([expected_root]),
            json!([]),
        ];
        assert_eq!(calls.try_recv().unwrap(), expected);
        assert!(calls.is_empty());
        let server = servers.next().await.expect("running test Java server");
        server.notify::<JavaProjectEvent>(json!({"eventType":200,"data":[expected_root]}));
        cx.run_until_parked();
        assert_eq!(status(cx), MavenSyncStatus::Requested);
        server.notify::<JavaProjectEvent>(json!({"eventType":100,"data":file_path_to_lsp_url(&directory.join("service")).unwrap()}));
        cx.run_until_parked();
        assert_eq!(status(cx), MavenSyncStatus::ModelReported);

        let service = file_path_to_lsp_url(&directory.join("service")).unwrap();
        *known.lock() = json!([
            expected_root,
            service,
            file_path_to_lsp_url(&directory.join("other")).unwrap()
        ]);
        let expected = vec![json!([]), json!([expected_root, service]), json!([])];
        fs.insert_file(
            directory.join("service/pom.xml"),
            b"<project>  </project>".to_vec(),
        )
        .await;
        settle(cx);
        assert_eq!(calls.try_recv().unwrap(), expected);
        assert_eq!(status(cx), MavenSyncStatus::Requested);
        server.notify::<JavaProjectEvent>(json!({"eventType":100,"data":service}));
        cx.run_until_parked();
        assert_eq!(status(cx), MavenSyncStatus::ModelReported);

        fs.insert_file(
            directory.join("service/pom.xml"),
            b"<project> </project>".to_vec(),
        )
        .await;
        fs.insert_file(
            directory.join("pom.xml"),
            format!("{root_pom}\n").into_bytes(),
        )
        .await;
        settle(cx);
        assert_eq!(calls.try_recv().unwrap(), expected);
        assert!(calls.is_empty());

        cx.update(|cx| {
            SettingsStore::update_global(cx, |settings, cx| {
                settings
                    .set_user_settings(
                        r#"{"project_environment":{"smart_mode":true,"maven_auto_sync":false}}"#,
                        cx,
                    )
                    .unwrap();
            })
        });
        fs.insert_file(
            directory.join("service/pom.xml"),
            b"<project><modules></project>".to_vec(),
        )
        .await;
        settle(cx);
        assert!(matches!(status(cx), MavenSyncStatus::Failed(_)));
        store.update(cx, |store, cx| store.sync_maven_project(root.clone(), cx));
        fs.insert_file(directory.join("service/pom.xml"), b"<project/>".to_vec())
            .await;
        settle(cx);
        assert_eq!(status(cx), MavenSyncStatus::Requested);
        assert_eq!(calls.try_recv().unwrap(), expected);
        fs.insert_file(directory.join("service/pom.xml"), b"<project />".to_vec())
            .await;
        settle(cx);
        assert_eq!(status(cx), MavenSyncStatus::NeedsSync);
        assert!(calls.is_empty());
        cx.update(|cx| {
            SettingsStore::update_global(cx, |settings, cx| {
                settings
                    .set_user_settings(r#"{"project_environment":{"smart_mode":false}}"#, cx)
                    .unwrap();
            })
        });
        store.update(cx, |store, cx| store.sync_maven_project(root.clone(), cx));
        settle(cx);
        assert!(calls.is_empty());
    }
}
