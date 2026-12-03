use gpui::{
    Action, App, Context, Entity, FocusHandle, Focusable, Subscription, TaskExt, WeakEntity, Window,
};
use project::{Project, ProjectPath};
use ui::prelude::*;
use util::{ResultExt, rel_path::RelPath};
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind},
};

struct SolutionKind;
impl ToolViewKind for SolutionKind {
    const NAME: &'static str = "Solution";
    const ICON: IconName = IconName::ListTree;
}
pub(super) fn register(workspace: &mut Workspace) {
    workspace.register_tool_factory(
        SolutionKind::NAME,
        SolutionKind::NAME,
        SolutionKind::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let project = workspace.project().clone();
                    let view = cx.new(|cx| SolutionTool {
                        workspace: workspace.weak_handle(),
                        focus: cx.focus_handle(),
                        _subscription: cx.observe(&project, |_, _, cx| cx.notify()),
                        project,
                    });
                    let panel = cx.new(|cx| ToolView::<SolutionKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}
struct SolutionTool {
    workspace: WeakEntity<Workspace>,
    project: Entity<Project>,
    focus: FocusHandle,
    _subscription: Subscription,
}
impl Focusable for SolutionTool {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for SolutionTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let project = self.project.read(cx);
        let roots = project.detected_projects(cx);
        v_flex()
            .id("solution-projects")
            .size_full()
            .track_focus(&self.focus)
            .overflow_y_scroll()
            .p_2()
            .gap_2()
            .when(roots.is_empty(), |this| {
                this.child(
                    Label::new("Open a project with a build manifest to see its structure")
                        .color(Color::Muted),
                )
            })
            .children(roots.into_iter().filter_map(|root| {
                let tree = project.worktree_for_id(root.worktree_id, cx)?.read(cx);
                let title = if root.path.is_empty() {
                    tree.root_name().to_string()
                } else {
                    root.path.as_unix_str().to_string()
                };
                let manifests = [
                    "pom.xml",
                    "build.gradle",
                    "build.gradle.kts",
                    "settings.gradle",
                    "settings.gradle.kts",
                    "package.json",
                    "pyproject.toml",
                    "go.mod",
                ]
                .into_iter()
                .filter_map(|name| {
                    let path = root.path.join(
                        RelPath::new(std::path::Path::new(name), util::paths::PathStyle::local())
                            .ok()?
                            .as_ref(),
                    );
                    tree.snapshot().entry_for_path(&path)?;
                    Some((
                        name,
                        ProjectPath {
                            worktree_id: root.worktree_id,
                            path: path.into(),
                        },
                    ))
                })
                .collect::<Vec<_>>();
                let target = lineloft_actions::OpenSettingsAtTarget::ProjectDirectory {
                    worktree_id: root.worktree_id.to_usize(),
                    path: root.path.as_unix_str().to_string(),
                };
                Some(
                    v_flex()
                        .p_2()
                        .gap_1()
                        .rounded(px(4.))
                        .bg(cx.theme().colors().element_background)
                        .child(Label::new(title))
                        .child(
                            Label::new(
                                root.kinds
                                    .iter()
                                    .map(|kind| kind.label())
                                    .collect::<Vec<_>>()
                                    .join(" · "),
                            )
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        )
                        .children(manifests.into_iter().map(|(name, path)| {
                            let workspace = self.workspace.clone();
                            Button::new(
                                SharedString::from(format!(
                                    "manifest-{}-{}",
                                    path.worktree_id.to_usize(),
                                    path.path.as_unix_str()
                                )),
                                name,
                            )
                            .on_click(move |_, window, cx| {
                                workspace
                                    .update(cx, |workspace, cx| {
                                        workspace
                                            .open_path(path.clone(), None, true, window, cx)
                                            .detach_and_log_err(cx)
                                    })
                                    .log_err();
                            })
                        }))
                        .child(
                            Button::new(
                                SharedString::from(format!(
                                    "solution-configure-{}-{}",
                                    root.worktree_id.to_usize(),
                                    root.path.as_unix_str()
                                )),
                                "Toolchains…",
                            )
                            .on_click(move |_, window, cx| {
                                window.dispatch_action(
                                    lineloft_actions::OpenSettingsPage {
                                        page: "Toolchains".into(),
                                        target: Some(target.clone()),
                                    }
                                    .boxed_clone(),
                                    cx,
                                )
                            }),
                        ),
                )
            }))
    }
}
