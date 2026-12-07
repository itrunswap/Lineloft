use gpui::i18n::{chinese, translate};
use gpui::{ReadGlobal, ScrollHandle, Task, prelude::*};
use project::{
    WorktreeId,
    development_environment::ResolvedProjectEnvironment,
    development_project::{DevelopmentProject, group_projects},
    project_settings::ProjectSettings,
};
use settings::{Settings as _, SettingsLocation};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::{
    PROJECT, SettingField, SettingItem, SettingsFieldMetadata, SettingsPage, SettingsPageItem,
    SettingsUiFile, SettingsWindow, SubPageLink, SubPageType, USER,
};

#[derive(Default)]
pub(crate) struct DevelopmentProjects {
    key: Vec<(WorktreeId, usize)>,
    groups: Vec<DevelopmentProject>,
    task: Option<Task<()>>,
}

impl SettingsWindow {
    pub(crate) fn refresh_development_projects(&mut self, cx: &mut gpui::Context<Self>) {
        let inputs = self
            .projects(cx)
            .into_iter()
            .filter(|project| project.read(cx).is_local())
            .flat_map(|project| {
                project
                    .read(cx)
                    .visible_worktrees(cx)
                    .map(|worktree| (project.read(cx).fs().clone(), worktree.read(cx).snapshot()))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let key = inputs
            .iter()
            .map(|(_, snapshot)| (snapshot.id(), snapshot.scan_id()))
            .collect::<Vec<_>>();
        if self.development_projects.key == key {
            return;
        }
        self.development_projects.key = key.clone();
        self.development_projects.groups.clear();
        self.development_projects.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            let groups = cx
                .background_spawn(async move {
                    let mut groups = Vec::new();
                    for (fs, snapshot) in inputs {
                        groups.extend(
                            group_projects(
                                &fs,
                                snapshot.abs_path(),
                                project::development_environment::detected_projects(&snapshot),
                            )
                            .await,
                        );
                    }
                    groups
                })
                .await;
            this.update(cx, |this, cx| {
                if this.development_projects.key == key {
                    this.development_projects.groups = groups;
                    this.development_projects.task = None;
                    cx.notify();
                }
            })
            .log_err();
        }));
    }
}
pub(crate) fn settings_page() -> SettingsPage {
    macro_rules! path_field {
        ($field:ident, $title:literal, $description:literal) => {
            SettingsPageItem::SettingItem(SettingItem {
                title: $title,
                description: $description,
                field: Box::new(SettingField {
                    organization_override: None,
                    json_path: Some(concat!("project_environment.", stringify!($field))),
                    pick: |content| {
                        content
                            .project
                            .project_environment
                            .as_ref()?
                            .$field
                            .as_ref()
                    },
                    write: |content, value, _| {
                        content
                            .project
                            .project_environment
                            .get_or_insert_default()
                            .$field = value
                    },
                }),
                metadata: Some(Box::new(SettingsFieldMetadata {
                    placeholder: Some("Automatic / inherited"),
                    display_confirm_button: true,
                    display_clear_button: true,
                    treat_missing_text_as_empty: true,
                    ..Default::default()
                })),
                files: USER | PROJECT,
            })
        };
    }
    macro_rules! toggle {
        ($field:ident, $title:literal, $description:literal) => {
            SettingsPageItem::SettingItem(SettingItem {
                title: $title,
                description: $description,
                field: Box::new(SettingField {
                    organization_override: None,
                    json_path: Some(concat!("project_environment.", stringify!($field))),
                    pick: |content| {
                        content
                            .project
                            .project_environment
                            .as_ref()?
                            .$field
                            .as_ref()
                    },
                    write: |content, value, _| {
                        content
                            .project
                            .project_environment
                            .get_or_insert_default()
                            .$field = value
                    },
                }),
                metadata: None,
                files: USER | PROJECT,
            })
        };
    }
    let overview = SubPageLink {
        title: "Detected Projects & Environment".into(),
        r#type: SubPageType::Other,
        description: Some(
            "Settings apply to the entire project. Inspect detected build roots and tool paths."
                .into(),
        ),
        search_aliases: &[
            "Maven",
            "JDK",
            "Node",
            "Python",
            "Go",
            "project environment",
        ],
        json_path: Some("project_environment"),
        in_json: true,
        files: USER | PROJECT,
        render: render_projects,
    };
    let smart_mode = SettingItem {
        title: "Smart Mode",
        description: "Prepare language services when a detected project is opened and trusted. View downloads and project import progress in the lightning menu.",
        field: Box::new(SettingField {
            organization_override: None,
            json_path: Some("project_environment.smart_mode"),
            pick: |content| {
                content
                    .project
                    .project_environment
                    .as_ref()
                    .and_then(|environment| environment.smart_mode.as_ref())
                    .or_else(|| content.global_lsp_settings.as_ref()?.auto_start.as_ref())
            },
            write: |content, value, _| {
                content
                    .project
                    .project_environment
                    .get_or_insert_default()
                    .smart_mode = value
            },
        }),
        metadata: None,
        files: USER | PROJECT,
    };
    SettingsPage {
        title: "Toolchains",
        items: vec![
            SettingsPageItem::SectionHeader("Projects"),
            SettingsPageItem::SubPageLink(overview),
            SettingsPageItem::SettingItem(smart_mode),
            toggle!(discover_tasks, "Discover Run Targets", "Discover manifest tasks across the workspace, including when no source file is open."),
            toggle!(prefer_wrapper, "Prefer Project Wrapper", "Use Maven/Gradle wrappers when present. Disable to use the configured local installation."),
            SettingsPageItem::SectionHeader("Java Runtime"),
            path_field!(java_home, "Project JDK", "JDK home directory for project analysis, builds and application launches. The Java language service uses its own managed runtime."),
            SettingsPageItem::SectionHeader("Maven"),
            toggle!(maven_auto_sync, "Sync Maven Projects on Change", "Update the Java project model after a pom.xml changes. You can also sync a Maven project from the Smart Mode menu."),
            path_field!(maven_path, "Maven Home or Executable", "Maven installation directory or mvn executable. A preferred project wrapper takes precedence for discovered tasks."),
            path_field!(maven_settings, "Maven User Settings", "settings.xml used by Java project import and Maven run targets. An explicit task --settings/-s argument takes precedence."),
            SettingsPageItem::SectionHeader("Gradle"),
            path_field!(gradle_path, "Gradle Home or Executable", "Gradle installation directory or executable. Project wrappers are preferred by default."),
            SettingsPageItem::SectionHeader("JavaScript / TypeScript / Vue"),
            path_field!(node_path, "Node.js Executable", "Project Node executable for running and debugging. Managed language-service tools remain independent."),
            path_field!(typescript_sdk, "TypeScript Compiler", "Project TypeScript SDK for JavaScript, TypeScript and Vue intelligence. Select the TypeScript package or its lib directory; automatic mode uses the project SDK or the managed fallback."),
            path_field!(package_manager, "Package Manager", "npm, pnpm, yarn, bun or an executable path. Empty detects packageManager and lock files in the project hierarchy."),
            SettingsPageItem::SectionHeader("Python"),
            path_field!(python_path, "Python Interpreter", "Python executable in a local, virtualenv, Conda or uv environment. Select the interpreter, not the environment manager."),
            SettingsPageItem::SectionHeader("Go"),
            path_field!(go_path, "Go SDK or Executable", "Go SDK directory or go executable used by project tasks and debugging."),
        ].into_boxed_slice(),
    }
}

fn render_projects(
    settings_window: &SettingsWindow,
    scroll: &ScrollHandle,
    _window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let projects = settings_window.projects(cx);
    let current_file = settings_window.current_file.clone();
    let environment = match &current_file {
        SettingsUiFile::Project((worktree_id, path)) => projects.iter().find_map(|project| {
            if !project.read(cx).is_local() {
                return None;
            }
            let worktree = project.read(cx).worktree_for_id(*worktree_id, cx)?;
            let settings = ProjectSettings::get(
                Some(SettingsLocation {
                    worktree_id: *worktree_id,
                    path,
                }),
                cx,
            )
            .project_environment
            .clone();
            Some(ResolvedProjectEnvironment::new(
                settings,
                &worktree.read(cx).abs_path(),
            ))
        }),
        _ => Some(ResolvedProjectEnvironment::new(
            ProjectSettings::get_global(cx).project_environment.clone(),
            std::path::Path::new(""),
        )),
    };
    let mut content = v_flex().id("project-environment-overview").size_full().overflow_y_scroll().track_scroll(scroll).p_6().gap_3()
        .child(Label::new(translate(cx, "Project environments")))
        .child(Label::new(translate(cx, "Project settings apply to the entire project. Detected modules inherit these defaults. Existing settings in subfolders remain effective and can be reviewed beside each tool.")).size(LabelSize::Small).color(Color::Muted))
        .child(Button::new("refresh-project-environments",translate(cx, "Refresh Projects")).on_click(cx.listener(|this,_,window,cx| {
            this.fetch_files(window,cx);
            cx.notify();
        })));
    if let Some(environment) = environment {
        let checked_settings = environment.settings.clone();
        let settings = environment.settings.clone();
        let file = current_file.clone();
        content = content
            .child(
                Button::new(
                    "validate-project-environment",
                    translate(cx, "Inspect Tools & Validate Paths"),
                )
                .style(ButtonStyle::Outlined)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.environment_check = Some((
                        file.clone(),
                        settings.clone(),
                        vec![translate(cx, "Checking…").into()],
                    ));
                    let environment = environment.clone();
                    let file = file.clone();
                    let settings = settings.clone();
                    let fs = <dyn fs::Fs>::global(cx);
                    cx.spawn(async move |this, cx| {
                        let issues = cx
                            .background_spawn(
                                async move { environment.inspection_report(&fs).await },
                            )
                            .await;
                        this.update(cx, |this, cx| {
                            if this.current_file == file
                                && this.environment_check.as_ref().is_some_and(
                                    |(checked_file, checked_settings, _)| {
                                        checked_file == &file && checked_settings == &settings
                                    },
                                )
                            {
                                this.environment_check = Some((file, settings, issues));
                                cx.notify();
                            }
                        })
                        .log_err();
                    })
                    .detach();
                    cx.notify();
                })),
            )
            .when_some(
                settings_window
                    .environment_check
                    .as_ref()
                    .filter(|(file, settings, _)| {
                        file == &current_file && settings == &checked_settings
                    }),
                |content, (_, _, messages)| {
                    content.children(
                        messages
                            .iter()
                            .map(|message| Label::new(message.clone()).size(LabelSize::Small)),
                    )
                },
            );
    }
    let mut count = 0;
    for group in &settings_window.development_projects.groups {
        for (module_index, detected) in std::iter::once(&group.root)
            .chain(group.modules.iter())
            .enumerate()
        {
            let file = SettingsUiFile::Project((detected.worktree_id, detected.path.clone()));
            let name = settings_window
                .display_name(&file, cx)
                .unwrap_or_else(|| detected.path.as_unix_str().to_owned());
            let kinds = detected
                .kinds
                .iter()
                .map(|kind| kind.label())
                .collect::<Vec<_>>()
                .join(" · ");
            let kind_label = if module_index == 0 {
                if chinese(cx) {
                    format!("{kinds} · {} 个模块", group.modules.len())
                } else {
                    format!("{kinds} · {} modules", group.modules.len())
                }
            } else {
                let overrides = settings::SettingsStore::global(cx)
                    .get_content_for_file(file.to_settings())
                    .and_then(|content| content.project.project_environment.as_ref())
                    .is_some();
                if overrides {
                    translate(cx, "Module · Custom settings").to_owned()
                } else {
                    translate(cx, "Module · Inherits project settings").to_owned()
                }
            };
            content = content.child(
                h_flex()
                    .gap_3()
                    .when(module_index > 0, |row| row.pl_4())
                    .child(
                        div()
                            .id(format!("detected-project-{count}"))
                            .tooltip(Tooltip::text(name.clone()))
                            .child(Label::new(name)),
                    )
                    .child(
                        Label::new(kind_label)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            );
            count += 1;
        }
        content = content.children(group.issues.iter().map(|issue| {
            Label::new(issue.clone())
                .size(LabelSize::Small)
                .color(Color::Warning)
        }));
    }
    if count == 0 {
        content = content.child(Label::new(translate(cx, if settings_window.development_projects.task.is_some() {
            "Inspecting project manifests…"
        } else {
            "No supported project manifests found yet. Open a folder or wait for its file scan to finish."
        })).color(Color::Muted));
    }
    content.into_any_element()
}
