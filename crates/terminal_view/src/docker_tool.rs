use anyhow::{Context as _, Result};
use db::kvp::KeyValueStore;
use futures::{
    FutureExt,
    future::{Either, select},
};
use gpui::{App, Context, Entity, FocusHandle, Focusable, Task, Window};
use serde::Deserialize;
use std::{path::PathBuf, time::Duration};
use ui::{Tooltip, prelude::*};
use util::ResultExt;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind, tool_empty_state},
};

const DOCKER_EXECUTABLE_KEY: &str = "lineloft.docker.executable";

struct DockerKind;
impl ToolViewKind for DockerKind {
    const NAME: &'static str = "Docker";
    const ICON: IconName = IconName::Server;
}
pub fn register(workspace: &mut Workspace) {
    workspace.register_tool_factory(
        DockerKind::NAME,
        DockerKind::NAME,
        DockerKind::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let view = cx.new(|cx| DockerTool::new(window, cx));
                    let panel = cx.new(|cx| ToolView::<DockerKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Container {
    #[serde(rename = "ID")]
    id: String,
    names: String,
    image: String,
    state: String,
    status: String,
    #[serde(default)]
    ports: String,
}
fn containers(output: &str) -> Result<Vec<Container>> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).context("Invalid Docker container response"))
        .collect()
}
async fn docker(
    executable: PathBuf,
    args: Vec<String>,
    executor: gpui::BackgroundExecutor,
) -> Result<String> {
    // Docker forwards a container's stderr separately even when `logs` succeeds.
    let include_stderr = args.first().is_some_and(|arg| arg == "logs");
    let run = async move {
        util::command::new_command(executable)
            .args(&args)
            .kill_on_drop(true)
            .output()
            .await
    };
    let output = match select(run.boxed(), executor.timer(Duration::from_secs(20)).boxed()).await {
        Either::Left((result, _)) => result
            .context("Cannot run Docker. Install Docker and start its engine, then Refresh")?,
        Either::Right(_) => anyhow::bail!(
            "Docker did not respond within 20 seconds. Check the active Docker context and engine"
        ),
    };
    if !output.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if include_stderr && !output.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    Ok(text)
}
struct DockerTool {
    executable: PathBuf,
    containers: Vec<Container>,
    selected: Option<String>,
    busy: bool,
    error: Option<String>,
    missing_executable: bool,
    show_details: bool,
    output: Entity<editor::Editor>,
    focus: FocusHandle,
    pending: Task<()>,
}
impl DockerTool {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let output = cx.new(|cx| {
            let mut editor = editor::Editor::multi_line(window, cx);
            editor.set_read_only(true);
            editor.set_show_gutter(false, cx);
            editor
        });
        let mut tool = Self {
            executable: KeyValueStore::global(cx)
                .read_kvp(DOCKER_EXECUTABLE_KEY)
                .log_err()
                .flatten()
                .map(PathBuf::from)
                .unwrap_or_else(|| "docker".into()),
            containers: Vec::new(),
            selected: None,
            busy: false,
            error: None,
            missing_executable: false,
            show_details: false,
            output,
            focus: cx.focus_handle(),
            pending: Task::ready(()),
        };
        tool.refresh(window, cx);
        tool
    }
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(
            vec![
                "ps".into(),
                "-a".into(),
                "--no-trunc".into(),
                "--format".into(),
                "{{json .}}".into(),
            ],
            true,
            window,
            cx,
        );
    }
    fn locate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Locate Docker executable".into()),
        });
        self.busy = true;
        cx.notify();
        self.pending = cx.spawn_in(window, async move |this, cx| {
            let result: Result<Option<PathBuf>> = async {
                let Some(path) = prompt.await??.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                let executor = cx.background_executor().clone();
                let version = cx
                    .background_spawn(docker(path.clone(), vec!["--version".into()], executor))
                    .await?;
                anyhow::ensure!(
                    version.starts_with("Docker version "),
                    "The selected file is not a Docker CLI executable"
                );
                Ok(Some(path))
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(Some(path)) => {
                        this.executable = path;
                        let path = this.executable.to_string_lossy().into_owned();
                        let store = KeyValueStore::global(cx);
                        cx.background_spawn(async move {
                            store.write_kvp(DOCKER_EXECUTABLE_KEY.into(), path).await
                        })
                        .detach_and_log_err(cx);
                        this.refresh(window, cx);
                    }
                    Ok(None) => {}
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            })
            .log_err();
        });
    }
    fn run(
        &mut self,
        args: Vec<String>,
        listing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.show_details = false;
        let executor = cx.background_executor().clone();
        let operation = args.first().cloned().unwrap_or_default();
        let work = cx.background_spawn(docker(self.executable.clone(), args, executor));
        self.pending = cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(text) if listing => match containers(&text) {
                        Ok(containers) => {
                            this.missing_executable = false;
                            if this.selected.as_ref().is_some_and(|id| {
                                !containers.iter().any(|container| &container.id == id)
                            }) {
                                this.selected = None;
                            }
                            this.containers = containers;
                        }
                        Err(error) => this.error = Some(error.to_string()),
                    },
                    Ok(text) => {
                        let text = text.chars().take(100_000).collect::<String>();
                        this.output
                            .update(cx, |editor, cx| editor.set_text(text, window, cx));
                        if operation == "start" || operation == "stop" {
                            this.refresh(window, cx);
                        }
                    }
                    Err(error) => {
                        this.missing_executable = error.chain().any(|cause| {
                            cause
                                .downcast_ref::<std::io::Error>()
                                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                        });
                        this.error = Some(format!("{error:#}"));
                        if listing {
                            this.containers.clear();
                            this.selected = None;
                        }
                    }
                }
                cx.notify();
            })
            .log_err();
        });
        cx.notify();
    }
}
impl Focusable for DockerTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for DockerTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.containers.is_empty() {
            let description = if self.busy {
                "Connecting to Docker…"
            } else if self.missing_executable {
                "No Docker executable found. Locate or install Docker to run Docker containers."
            } else if self.error.is_some() {
                "Cannot connect to Docker. Start the engine or check the selected Docker executable."
            } else {
                "No containers in the current Docker context."
            };
            return v_flex()
                .size_full()
                .track_focus(&self.focus)
                .child(tool_empty_state(
                    if self.error.is_some() {
                        IconName::Warning
                    } else {
                        DockerKind::ICON
                    },
                    "Docker",
                    gpui::i18n::translate(cx, description),
                    Some(
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new(
                                            "locate-docker",
                                            gpui::i18n::translate(cx, "Locate Docker…"),
                                        )
                                        .disabled(self.busy)
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.locate(window, cx)
                                            }),
                                        ),
                                    )
                                    .child(
                                        Button::new(
                                            "retry-docker",
                                            gpui::i18n::translate(cx, "Refresh"),
                                        )
                                        .disabled(self.busy)
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.refresh(window, cx)
                                            }),
                                        ),
                                    ),
                            )
                            .when(self.error.is_some(), |this| {
                                this.child(
                                    Button::new(
                                        "docker-details",
                                        gpui::i18n::translate(
                                            cx,
                                            if self.show_details {
                                                "Hide Details"
                                            } else {
                                                "Show Details"
                                            },
                                        ),
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.show_details = !this.show_details;
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .when(self.show_details, |this| {
                                this.child(
                                    Label::new(self.error.clone().unwrap_or_default())
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                            })
                            .into_any_element(),
                    ),
                ))
                .into_any_element();
        }
        let mut toolbar = h_flex()
            .h(px(32.))
            .px_2()
            .gap_1()
            .child(
                Label::new(gpui::i18n::translate(
                    cx,
                    "Containers · local Docker context",
                ))
                .size(LabelSize::Small),
            )
            .child(div().flex_1())
            .child(
                IconButton::new("docker-executable", IconName::Settings)
                    .disabled(self.busy)
                    .tooltip(Tooltip::localized("Locate Docker"))
                    .on_click(cx.listener(|this, _, window, cx| this.locate(window, cx))),
            )
            .child(
                IconButton::new("refresh-containers", IconName::ArrowCircle)
                    .disabled(self.busy)
                    .tooltip(Tooltip::localized("Refresh Containers"))
                    .on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx))),
            );
        if let Some(id) = &self.selected {
            for (label, operation) in [
                ("Start", "start"),
                ("Stop", "stop"),
                ("Logs", "logs"),
                ("Inspect", "inspect"),
            ] {
                let id = id.clone();
                toolbar = toolbar.child(
                    Button::new(operation, gpui::i18n::translate(cx, label))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let mut args = vec![operation.to_string()];
                            if operation == "logs" {
                                args.extend(["--tail".into(), "200".into()]);
                            }
                            args.push(id.clone());
                            this.run(args, false, window, cx);
                        })),
                );
            }
        }
        v_flex()
            .size_full()
            .min_h_0()
            .track_focus(&self.focus)
            .child(toolbar)
            .when(self.busy, |this| {
                this.child(
                    div().px_3().child(
                        Label::new(gpui::i18n::translate(cx, "Loading…")).color(Color::Muted),
                    ),
                )
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(div().p_3().child(Label::new(error).color(Color::Error)))
            })
            .when(
                !self.busy && self.error.is_none() && self.containers.is_empty(),
                |this| {
                    this.child(
                        div().p_3().child(
                            Label::new(gpui::i18n::translate(
                                cx,
                                "No containers in the current Docker context",
                            ))
                            .color(Color::Muted),
                        ),
                    )
                },
            )
            .child(
                v_flex()
                    .id("docker-containers")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(self.containers.iter().map(|container| {
                        let id = container.id.clone();
                        v_flex()
                            .id(SharedString::from(id.clone()))
                            .px_3()
                            .py_2()
                            .rounded(px(4.))
                            .when(self.selected.as_ref() == Some(&id), |this| {
                                this.bg(cx.theme().colors().element_selected)
                            })
                            .hover(|this| this.bg(cx.theme().colors().element_hover))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Icon::new(IconName::Circle).size(IconSize::XSmall).color(
                                            if container.state == "running" {
                                                Color::Success
                                            } else {
                                                Color::Muted
                                            },
                                        ),
                                    )
                                    .child(Label::new(container.names.clone()))
                                    .child(
                                        Label::new(container.status.clone())
                                            .size(LabelSize::Small)
                                            .color(Color::Muted),
                                    ),
                            )
                            .child(
                                Label::new(format!("{}  {}", container.image, container.ports))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = Some(id.clone());
                                cx.notify();
                            }))
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(cx.theme().colors().border)
                    .child(self.output.clone()),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fleet_docker_parses_multiple_containers_and_reports_bad_responses() {
        let json = r#"{"ID":"abc","Names":"api","Image":"app:latest","State":"running","Status":"Up 1 hour"}
{"ID":"def","Names":"db","Image":"postgres","State":"exited","Status":"Exited (0)","Ports":""}"#;
        let rows = containers(json).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].names, "api");
        assert_eq!(rows[1].state, "exited");
        assert!(containers("daemon failed").is_err());
        assert!(containers("").unwrap().is_empty());
    }
}
