use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use db::kvp::KeyValueStore;
use gpui::{Entity, Global, ReadGlobal, Role, Subscription, Task};
use settings::{SettingsStore, Shell};
use ui::{ButtonLike, ContextMenu, PopoverMenu, PopoverMenuHandle, Tooltip, prelude::*};
use ui_input::InputField;
use util::ResultExt;

use crate::{
    SettingField, SettingsFieldMetadata, SettingsUiFile, all_projects, update_settings_file,
};

const LIBRARY_KEY: &str = "lineloft.terminal-profiles.v1";

#[derive(Default)]
struct ShellLibrary {
    profiles: Vec<Shell>,
    error: Option<String>,
    save: Option<Task<()>>,
}
struct GlobalShellLibrary(Entity<ShellLibrary>);
impl Global for GlobalShellLibrary {}

impl ShellLibrary {
    fn global(cx: &mut App) -> Entity<Self> {
        if let Some(library) = cx.try_global::<GlobalShellLibrary>() {
            return library.0.clone();
        }
        let saved = KeyValueStore::global(cx)
            .read_kvp(LIBRARY_KEY)
            .and_then(|value| {
                value
                    .map(|value| serde_json::from_str(&value).map_err(Into::into))
                    .transpose()
            });
        let library = cx.new(|_| match saved {
            Ok(profiles) => Self {
                profiles: profiles.unwrap_or_default(),
                ..Default::default()
            },
            Err(error) => Self {
                error: Some(error.to_string()),
                ..Default::default()
            },
        });
        cx.set_global(GlobalShellLibrary(library.clone()));
        library
    }

    fn add(&mut self, profile: Shell, original: Option<Shell>, cx: &mut Context<Self>) {
        if let Some(original) = original {
            self.profiles.retain(|saved| *saved != original);
        }
        if !self.profiles.contains(&profile) {
            self.profiles.push(profile);
        }
        let value = match serde_json::to_string(&self.profiles) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let database = KeyValueStore::global(cx);
        let previous = self.save.take();
        self.save = Some(cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let result = database.write_kvp(LIBRARY_KEY.into(), value).await;
            this.update(cx, |this, cx| {
                this.error = result.err().map(|error| error.to_string());
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }
}

pub(super) fn render(
    field: SettingField<Shell>,
    file: SettingsUiFile,
    _: Option<&SettingsFieldMetadata>,
    _: &'static str,
    _: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let key = SharedString::from(format!("terminal-profile-{file:?}"));
    let state = window.use_keyed_state(key, cx, move |_, cx| {
        let remote = if let SettingsUiFile::Project((id, _)) = &file {
            all_projects(None, cx)
                .find(|project| project.read(cx).worktree_for_id(*id, cx).is_some())
                .is_some_and(|project| !project.read(cx).is_local())
        } else {
            false
        };
        let library = ShellLibrary::global(cx);
        let subscription = cx.observe(&library, |_: &mut ShellField, _, cx| cx.notify());
        let mut state = ShellField {
            field,
            file,
            library,
            remote,
            detected: Vec::new(),
            discovery: None,
            editor: None,
            pending: None,
            error: None,
            menu_handle: PopoverMenuHandle::default(),
            _subscription: subscription,
        };
        state.refresh(cx);
        state
    });
    state.into_any_element()
}

struct ProfileEditor {
    original: Option<Shell>,
    program: Entity<InputField>,
    name: Entity<InputField>,
    arguments: Vec<Entity<InputField>>,
}

struct ShellField {
    field: SettingField<Shell>,
    file: SettingsUiFile,
    library: Entity<ShellLibrary>,
    remote: bool,
    detected: Vec<Shell>,
    discovery: Option<Task<()>>,
    editor: Option<ProfileEditor>,
    pending: Option<Task<()>>,
    error: Option<String>,
    menu_handle: PopoverMenuHandle<ContextMenu>,
    _subscription: Subscription,
}

fn input(text: &str, placeholder: &str, window: &mut Window, cx: &mut App) -> Entity<InputField> {
    cx.new(|cx| {
        let input = InputField::new(window, cx, placeholder);
        input.set_text(text, window, cx);
        input
    })
}

fn details(shell: &Shell) -> (String, String) {
    let (program, args, name) = match shell {
        Shell::System => return ("System default".into(), util::shell::get_system_shell()),
        Shell::Program(program) => (program, &[][..], None),
        Shell::WithArguments {
            program,
            args,
            title_override,
        } => (program, args.as_slice(), title_override.as_ref()),
    };
    let label = name
        .filter(|name| !name.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            Path::new(program)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    (
        label,
        std::iter::once(program.as_str())
            .chain(args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn shell_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &[
            "pwsh.exe",
            "powershell.exe",
            "cmd.exe",
            "bash.exe",
            "nu.exe",
            "wsl.exe",
        ]
    } else {
        &["zsh", "bash", "fish", "nu", "sh"]
    }
}

fn discover() -> Vec<Shell> {
    let mut directories = Vec::new();
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let system = PathBuf::from(root).join("System32");
            directories.extend([system.join("WindowsPowerShell/v1.0"), system]);
        }
        for key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(root) = std::env::var_os(key) {
                let root = PathBuf::from(root);
                directories.extend([root.join("PowerShell/7"), root.join("Git/bin")]);
            }
        }
        if let Some(bash) = util::shell::get_windows_bash() {
            if let Some(parent) = Path::new(&bash).parent() {
                directories.push(parent.to_owned());
            }
        }
    }
    #[cfg(not(windows))]
    if let Ok(shells) = std::fs::read_to_string("/etc/shells") {
        directories.extend(
            shells
                .lines()
                .filter(|line| line.starts_with('/'))
                .filter_map(|line| Path::new(line).parent().map(Path::to_owned)),
        );
    }
    if let Some(path) = std::env::var_os("PATH") {
        directories.extend(std::env::split_paths(&path));
    }
    let mut paths = Vec::new();
    for directory in directories {
        for name in shell_names() {
            let path = directory.join(name);
            if path.is_file()
                && !paths
                    .iter()
                    .any(|existing: &PathBuf| same_program_path(existing, &path))
            {
                paths.push(path);
            }
        }
    }
    paths
        .into_iter()
        .map(|path| Shell::Program(path.to_string_lossy().into_owned()))
        .collect()
}

fn same_program_path(left: &Path, right: &Path) -> bool {
    // PATH and installation directories can use different separators on Windows.
    let left = left.components().collect::<PathBuf>();
    let right = right.components().collect::<PathBuf>();
    project::development_toolchains::same_path(&left, &right)
}

fn resolve_program(program: &str) -> Result<PathBuf> {
    let path = PathBuf::from(program.trim().trim_matches('"'));
    if path.is_dir() {
        let candidates = [path.clone(), path.join("bin")]
            .into_iter()
            .flat_map(|directory| shell_names().iter().map(move |name| directory.join(name)))
            .filter(|path| path.is_file())
            .collect::<Vec<_>>();
        ensure!(
            candidates.len() == 1,
            "Choose the shell executable inside this folder; it contains zero or multiple supported shells."
        );
        return candidates
            .into_iter()
            .next()
            .context("No shell executable found");
    }
    if path.is_file() {
        return Ok(path);
    }
    if path.components().count() == 1 && !program.trim().is_empty() {
        if let Some(search) = std::env::var_os("PATH") {
            for directory in std::env::split_paths(&search) {
                let candidate = directory.join(&path);
                if candidate.is_file() {
                    return Ok(candidate);
                }
                if cfg!(windows) && candidate.extension().is_none() {
                    let candidate = candidate.with_extension("exe");
                    if candidate.is_file() {
                        return Ok(candidate);
                    }
                }
            }
        }
    }
    anyhow::bail!(
        "Shell executable not found. Choose a program file, and enter its arguments separately."
    )
}

impl ShellField {
    fn current(&self, cx: &App) -> Shell {
        SettingsStore::global(cx)
            .get_value_from_file(self.file.to_settings(), self.field.pick)
            .1
            .cloned()
            .unwrap_or_default()
    }

    fn select(&mut self, shell: Option<Shell>, window: &mut Window, cx: &mut Context<Self>) {
        let write = self.field.write;
        self.error = update_settings_file(
            self.file.clone(),
            self.field.json_path,
            window,
            cx,
            move |settings, cx| write(settings, shell, cx),
        )
        .err()
        .map(|error| error.to_string());
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.remote {
            return;
        }
        let task = cx.background_spawn(async { discover() });
        self.discovery = Some(cx.spawn(async move |this, cx| {
            let detected = task.await;
            this.update(cx, |this, cx| {
                this.detected = detected;
                this.discovery = None;
                cx.notify();
            })
            .log_err();
        }));
    }

    fn edit(&mut self, shell: Shell, window: &mut Window, cx: &mut Context<Self>) {
        let original = self
            .library
            .read(cx)
            .profiles
            .contains(&shell)
            .then(|| shell.clone());
        let (program, args, name) = match shell {
            Shell::System => (String::new(), Vec::new(), String::new()),
            Shell::Program(program) => (program, Vec::new(), String::new()),
            Shell::WithArguments {
                program,
                args,
                title_override,
            } => (program, args, title_override.unwrap_or_default()),
        };
        self.editor = Some(ProfileEditor {
            original,
            program: input(&program, "Shell executable", window, cx),
            name: input(&name, "Optional profile / tab name", window, cx),
            arguments: args
                .iter()
                .map(|argument| input(argument, "One argument", window, cx))
                .collect(),
        });
        self.error = None;
        cx.notify();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote || self.pending.is_some() {
            return;
        }
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: true,
            multiple: false,
            prompt: Some("Choose shell executable or installation folder".into()),
        });
        self.pending = Some(cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let Some(path) = prompt.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                cx.background_spawn(
                    async move { resolve_program(&path.to_string_lossy()).map(Some) },
                )
                .await
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.pending = None;
                match result {
                    Ok(Some(program)) => {
                        if let Some(editor) = &this.editor {
                            editor.program.update(cx, |field, cx| {
                                field.set_text(&program.to_string_lossy(), window, cx)
                            });
                        } else {
                            this.edit(
                                Shell::Program(program.to_string_lossy().into_owned()),
                                window,
                                cx,
                            );
                        }
                    }
                    Ok(None) => {}
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            })
            .log_err();
        }));
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        let program = editor.program.read(cx).text(cx).trim().to_owned();
        let args = editor
            .arguments
            .iter()
            .map(|field| field.read(cx).text(cx))
            .collect();
        let name = editor.name.read(cx).text(cx).trim().to_owned();
        let remote = self.remote;
        let original = editor.original.clone();
        if self.pending.is_some() {
            return;
        }
        let task = cx.background_spawn(async move {
            ensure!(!program.is_empty(), "Choose a shell executable.");
            let program = if remote {
                program
            } else {
                resolve_program(&program)?.to_string_lossy().into_owned()
            };
            anyhow::Ok(Shell::WithArguments {
                program,
                args,
                title_override: (!name.is_empty()).then_some(name),
            })
        });
        self.pending = Some(cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.pending = None;
                match result {
                    Ok(shell) => {
                        this.select(Some(shell.clone()), window, cx);
                        if this.error.is_none() {
                            if !this.remote {
                                this.library
                                    .update(cx, |library, cx| library.add(shell, original, cx));
                            }
                            this.editor = None;
                        }
                    }
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            })
            .log_err();
        }));
    }
}

impl Render for ShellField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.current(cx);
        let (mut label, description) = details(&current);
        if matches!(current, Shell::System) {
            label = gpui::i18n::translate(cx, "System default").into();
        }
        let mut choices = vec![(Shell::System, "System")];
        if !self.remote {
            choices.extend(
                self.detected
                    .iter()
                    .cloned()
                    .map(|shell| (shell, "Detected")),
            );
            choices.extend(
                self.library
                    .read(cx)
                    .profiles
                    .iter()
                    .cloned()
                    .map(|shell| (shell, "Saved")),
            );
        }
        if !choices.iter().any(|(shell, _)| *shell == current) {
            choices.push((current.clone(), "Current"));
        }
        let this = cx.entity().downgrade();
        let expanded = self.menu_handle.is_deployed();
        let show_handle = self.menu_handle.clone();
        let hide_handle = self.menu_handle.clone();
        let menu = PopoverMenu::new("shell-profiles")
            .with_handle(self.menu_handle.clone())
            .full_width(true)
            .trigger_with_tooltip(
                ButtonLike::new("shell-profile-trigger")
                    .style(ButtonStyle::Transparent)
                    .selected_style(ButtonStyle::Transparent)
                    .full_width()
                    .height(px(24.).into())
                    .aria_role(Role::ComboBox)
                    .aria_label("Default Terminal Profile")
                    .aria_value(label.clone())
                    .aria_expanded(expanded)
                    .on_a11y_action(gpui::accesskit::Action::Expand, move |_, window, cx| {
                        show_handle.show(window, cx)
                    })
                    .on_a11y_action(gpui::accesskit::Action::Collapse, move |_, _, cx| {
                        hide_handle.hide(cx)
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .justify_between()
                            .gap_2()
                            .child(Label::new(label).truncate())
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronUp
                                } else {
                                    IconName::ChevronDown
                                })
                                .size(IconSize::XSmall),
                            ),
                    ),
                Tooltip::text(description),
            )
            .anchor(gpui::Anchor::TopLeft)
            .attach(gpui::Anchor::BottomLeft)
            .offset(gpui::point(px(0.), px(1.)))
            .menu(move |window, cx| {
                Some(ContextMenu::build(window, cx, |mut menu, _, cx| {
                    menu = menu.fixed_width(px(320.).into());
                    for (shell, source) in &choices {
                        let source = gpui::i18n::translate(cx, *source);
                        let (mut label, description) = details(shell);
                        if matches!(shell, Shell::System) {
                            label = gpui::i18n::translate(cx, "System default").into();
                        }
                        let selected = *shell == current;
                        let shell = shell.clone();
                        let this = this.clone();
                        menu = menu.custom_entry(
                            move |_, _| {
                                v_flex()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .child(Label::new(if selected {
                                                format!("✓ {label}")
                                            } else {
                                                label.clone()
                                            }))
                                            .child(
                                                Label::new(source)
                                                    .color(Color::Muted)
                                                    .size(LabelSize::Small),
                                            ),
                                    )
                                    .child(
                                        Label::new(description.clone())
                                            .color(Color::Muted)
                                            .size(LabelSize::Small)
                                            .truncate(),
                                    )
                                    .into_any_element()
                            },
                            move |window, cx| {
                                this.update(cx, |this, cx| {
                                    this.select(Some(shell.clone()), window, cx)
                                })
                                .log_err();
                            },
                        );
                    }
                    let add_this = this.clone();
                    let edit_this = this.clone();
                    let reset_this = this.clone();
                    let refresh_this = this.clone();
                    menu.separator()
                        .entry(
                            gpui::i18n::translate(cx, "Add Terminal Profile…"),
                            None,
                            move |window, cx| {
                                add_this
                                    .update(cx, |this, cx| this.edit(Shell::System, window, cx))
                                    .log_err();
                            },
                        )
                        .entry(
                            gpui::i18n::translate(cx, "Edit Current Profile…"),
                            None,
                            move |window, cx| {
                                edit_this
                                    .update(cx, |this, cx| this.edit(this.current(cx), window, cx))
                                    .log_err();
                            },
                        )
                        .entry(
                            gpui::i18n::translate(cx, "Refresh Detected Shells"),
                            None,
                            move |_, cx| {
                                refresh_this
                                    .update(cx, |this, cx| this.refresh(cx))
                                    .log_err();
                            },
                        )
                        .entry(
                            gpui::i18n::translate(cx, "Restore Inherited Setting"),
                            None,
                            move |window, cx| {
                                reset_this
                                    .update(cx, |this, cx| this.select(None, window, cx))
                                    .log_err();
                            },
                        )
                }))
            });
        v_flex()
            .w(px(320.))
            .flex_shrink_0()
            .gap_2()
            .child(
                div()
                    .rounded_sm()
                    .bg(cx.theme().colors().element_selected)
                    .hover(|style| style.bg(cx.theme().colors().element_hover))
                    .child(menu),
            )
            .when(self.discovery.is_some(), |this| {
                this.child(
                    Label::new(gpui::i18n::translate(cx, "Detecting installed shells…"))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            })
            .when_some(self.editor.as_ref(), |this, editor| {
                this.child(editor.name.clone())
                    .child(
                        h_flex()
                            .gap_1()
                            .child(div().flex_1().child(editor.program.clone()))
                            .child(
                                Button::new("browse-shell", gpui::i18n::translate(cx, "Browse…"))
                                    .disabled(self.remote || self.pending.is_some())
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.browse(window, cx)),
                                    ),
                            ),
                    )
                    .child(
                        Label::new(gpui::i18n::translate(
                            cx,
                            "Arguments (one per field; no enclosing quotes)",
                        ))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    )
                    .children(
                        editor
                            .arguments
                            .iter()
                            .enumerate()
                            .map(|(index, argument)| {
                                h_flex()
                                    .gap_1()
                                    .child(div().flex_1().child(argument.clone()))
                                    .child(
                                        IconButton::new(
                                            ("remove-shell-argument", index),
                                            IconName::Close,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(editor) = &mut this.editor {
                                                    if index < editor.arguments.len() {
                                                        editor.arguments.remove(index);
                                                    }
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                            }),
                    )
                    .child(
                        Button::new(
                            "add-shell-argument",
                            gpui::i18n::translate(cx, "Add Argument"),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(editor) = &mut this.editor {
                                editor.arguments.push(input("", "One argument", window, cx));
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new(
                                    "save-shell-profile",
                                    gpui::i18n::translate(cx, "Save and Select"),
                                )
                                .disabled(self.pending.is_some())
                                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                            )
                            .child(
                                Button::new(
                                    "cancel-shell-profile",
                                    gpui::i18n::translate(cx, "Cancel"),
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.editor = None;
                                        this.error = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
            })
            .when_some(
                self.error.clone().or(self.library.read(cx).error.clone()),
                |this, error| {
                    this.child(Label::new(error).size(LabelSize::Small).color(Color::Error))
                },
            )
    }
}

pub(super) fn directory_picker<T: From<String> + AsRef<str> + Clone + 'static>(
    field: SettingField<T>,
    file: SettingsUiFile,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if let SettingsUiFile::Project((id, _)) = &file {
        let remote = all_projects(None, cx)
            .find(|project| project.read(cx).worktree_for_id(*id, cx).is_some())
            .is_some_and(|project| !project.read(cx).is_local());
        if remote {
            return Label::new(gpui::i18n::translate(
                cx,
                "Enter a directory on the remote host.",
            ))
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element();
        }
    }
    let error = window.use_keyed_state(
        SharedString::from(format!("directory-error-{file:?}")),
        cx,
        |_, _| None::<String>,
    );
    let error_for_click = error.clone();
    v_flex()
        .gap_1()
        .child(
            Button::new(
                "browse-terminal-directory",
                gpui::i18n::translate(cx, "Browse Folder…"),
            )
            .on_click(move |_, window, cx| {
                let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Choose terminal working directory".into()),
                });
                let field = field.clone();
                let file = file.clone();
                let error = error_for_click.clone();
                window
                    .spawn(cx, async move |cx| {
                        let result = async {
                            let Some(path) =
                                prompt.await??.and_then(|paths| paths.into_iter().next())
                            else {
                                return Ok(());
                            };
                            cx.update(|window, cx| {
                                update_settings_file(
                                    file,
                                    field.json_path,
                                    window,
                                    cx,
                                    move |settings, cx| {
                                        (field.write)(
                                            settings,
                                            Some(T::from(path.to_string_lossy().into_owned())),
                                            cx,
                                        )
                                    },
                                )
                            })?
                        }
                        .await;
                        error.update(cx, |error, cx| {
                            *error = result.err().map(|error: anyhow::Error| error.to_string());
                            cx.notify();
                        });
                        anyhow::Ok(())
                    })
                    .detach_and_log_err(cx);
            }),
        )
        .when_some(error.read(cx).clone(), |this, error| {
            this.child(Label::new(error).size(LabelSize::Small).color(Color::Error))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn shell_discovery_deduplicates_separator_and_case_variants() {
        assert!(same_program_path(
            Path::new("C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"),
            Path::new(r"c:\windows\System32\WindowsPowerShell\v1.0\powershell.exe"),
        ));
        assert!(!same_program_path(
            Path::new("C:/Program Files/Git/bin/bash.exe"),
            Path::new("C:/Windows/System32/bash.exe"),
        ));
    }

    #[test]
    fn terminal_profile_preserves_name_and_separate_arguments() {
        let shell = Shell::WithArguments {
            program: "C:/Program Files/PowerShell/7/pwsh.exe".into(),
            args: vec![
                "-NoLogo".into(),
                "-WorkingDirectory".into(),
                "C:/My Projects".into(),
            ],
            title_override: Some("PowerShell 7".into()),
        };
        let encoded = serde_json::to_string(&shell).unwrap();
        assert_eq!(serde_json::from_str::<Shell>(&encoded).unwrap(), shell);
        assert_eq!(details(&shell).0, "PowerShell 7");
    }

    #[cfg(windows)]
    #[test]
    fn terminal_profile_resolves_install_folder_and_rejects_command_lines() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let folder = system.join("WindowsPowerShell/v1.0");
        assert_eq!(
            resolve_program(&folder.to_string_lossy()).unwrap(),
            folder.join("powershell.exe")
        );
        assert!(
            resolve_program(&format!(
                "{} -NoLogo",
                folder.join("powershell.exe").display()
            ))
            .is_err()
        );
        assert_eq!(
            resolve_program(&format!("\"{}\"", system.join("cmd.exe").display())).unwrap(),
            system.join("cmd.exe")
        );
        assert!(resolve_program("").is_err());
    }
}
