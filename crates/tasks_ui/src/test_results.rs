use anyhow::Context as _;
use editor::items::open_resolved_target;
use gpui::i18n::translate;
use gpui::{
    App, AppContext as _, Entity, EventEmitter, FocusHandle, Focusable, Render, Subscription, Task,
    WeakEntity, actions, uniform_list,
};
use project::Project;
use std::{path::PathBuf, sync::Arc};
use task::test_report::TestOutcome;
use ui::{Button, ButtonStyle, Color, Label, LabelCommon, prelude::*};
use util::paths::PathWithPosition;
use workspace::{
    Item, Workspace,
    notifications::NotifyTaskExt as _,
    path_link::{PathMatching, resolve_open_target},
};

actions!(tasks, [ShowTestResults]);

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _, _| {
        workspace.register_action(|workspace, _: &ShowTestResults, window, cx| {
            if let Some(item) = workspace.item_of_type::<TestResultsView>(cx) {
                workspace.activate_item(&item, true, true, window, cx);
                return;
            }
            let project = workspace.project().clone();
            let workspace_handle = cx.entity().downgrade();
            let item = cx.new(|cx| TestResultsView {
                _subscription: cx.observe(&project, |this: &mut TestResultsView, project, cx| {
                    let latest_report = project.read(cx).test_reports().first().cloned();
                    let unchanged = match (&this.latest_report, &latest_report) {
                        (Some(previous), Some(latest)) => Arc::ptr_eq(previous, latest),
                        (None, None) => true,
                        _ => false,
                    };
                    if !unchanged {
                        this.latest_report = latest_report;
                        this.selected_run = 0;
                        this.selected_case = None;
                        cx.notify();
                    }
                }),
                latest_report: project.read(cx).test_reports().first().cloned(),
                project,
                workspace: workspace_handle,
                focus_handle: cx.focus_handle(),
                selected_run: 0,
                selected_case: None,
            });
            workspace.add_item_to_active_pane(Box::new(item), None, true, window, cx);
        });
    })
    .detach();
}

struct TestResultsView {
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    selected_run: usize,
    selected_case: Option<usize>,
    latest_report: Option<Arc<task::test_report::TestRunReport>>,
    _subscription: Subscription,
}

impl EventEmitter<()> for TestResultsView {}
impl Focusable for TestResultsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl Item for TestResultsView {
    type Event = ();
    fn to_item_events(_: &(), _: &mut dyn FnMut(workspace::item::ItemEvent)) {}
    fn tab_content_text(&self, _: usize, cx: &App) -> SharedString {
        translate(cx, "Test Results").into()
    }
    fn telemetry_event_text(&self) -> Option<&'static str> {
        None
    }
}

fn outcome_color(outcome: TestOutcome) -> Color {
    match outcome {
        TestOutcome::Passed => Color::Success,
        TestOutcome::Failed => Color::Error,
        TestOutcome::Skipped => Color::Muted,
        TestOutcome::Cancelled | TestOutcome::Incomplete => Color::Warning,
    }
}

fn open_test_source(
    workspace: &WeakEntity<Workspace>,
    file: PathBuf,
    line: Option<u32>,
    search_root: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) -> Task<anyhow::Result<()>> {
    let snapshots = workspace
        .upgrade()
        .map(|workspace| {
            workspace
                .read(cx)
                .project()
                .read(cx)
                .worktrees(cx)
                .map(|worktree| worktree.read(cx).snapshot())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let location = PathWithPosition {
        path: file,
        row: line.filter(|line| *line > 0),
        column: None,
    };
    let target = resolve_open_target(
        workspace,
        PathMatching::Exact,
        &location.to_string(&|path| path.to_string_lossy().into_owned()),
        None,
        cx,
    );
    let workspace = workspace.clone();
    window.spawn(cx, async move |cx| {
        let target = if let Some(target) = target.await {
            target
        } else {
            let candidates = cx
                .background_spawn(async move {
                    let root = search_root.context("Test source file was not found")?;
                    let relative = location.path.strip_prefix(&root)?;
                    anyhow::ensure!(
                        !relative.as_os_str().is_empty()
                            && !relative
                                .components()
                                .any(|part| part == std::path::Component::ParentDir),
                        "Test source path escapes its task directory"
                    );
                    let mut candidates = std::collections::BTreeSet::new();
                    // Java reports often contain package-relative paths. Resolve
                    // conventional source roots directly: deeply nested sources
                    // may not have been indexed under file_scan_depth yet.
                    let source_roots = [
                        "src/test/java",
                        "src/test/kotlin",
                        "src/test/groovy",
                        "src/test/scala",
                        "src/main/java",
                        "src/main/kotlin",
                        "src/main/groovy",
                        "src/main/scala",
                    ];
                    for source_root in source_roots {
                        candidates.insert(root.join(source_root).join(relative));
                    }
                    for snapshot in snapshots {
                        for entry in snapshot.files(false, 0) {
                            let absolute = snapshot.abs_path().join(entry.path.as_std_path());
                            if absolute.starts_with(&root) && absolute.ends_with(relative) {
                                candidates.insert(absolute);
                            }
                        }
                        for directory in snapshot.directories(false, 0) {
                            let absolute = snapshot.abs_path().join(directory.path.as_std_path());
                            if absolute.starts_with(&root)
                                && source_roots
                                    .iter()
                                    .any(|source_root| absolute.ends_with(source_root))
                            {
                                candidates.insert(absolute.join(relative));
                            }
                        }
                    }
                    anyhow::Ok(candidates)
                })
                .await?;
            let mut resolved: Option<workspace::path_link::OpenTarget> = None;
            for file in candidates {
                if let Some(target) = cx
                    .update(|_, cx| {
                        resolve_open_target(
                            &workspace,
                            PathMatching::Exact,
                            &PathWithPosition {
                                path: file,
                                row: line.filter(|line| *line > 0),
                                column: None,
                            }
                            .to_string(&|path| path.to_string_lossy().into_owned()),
                            None,
                            cx,
                        )
                    })?
                    .await
                    .filter(|target| target.is_file())
                {
                    if let Some(previous) = &resolved {
                        anyhow::ensure!(
                            previous.path().path == target.path().path,
                            "More than one test source matches; open the file from the project tree"
                        );
                    }
                    resolved = Some(target);
                }
            }
            resolved.context("Test source file was not found")?
        };
        anyhow::ensure!(target.is_file(), "Test source is not a file");
        anyhow::ensure!(
            open_resolved_target(&workspace, &target, cx).await?,
            "Test source could not be opened"
        );
        Ok(())
    })
}

impl Render for TestResultsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reports = self.project.read(cx).test_reports();
        let Some(report) = reports.get(self.selected_run).cloned() else {
            return v_flex().size_full().p_4().gap_2().track_focus(&self.focus_handle)
                .child(Label::new(translate(cx, "No structured test results yet")))
                .child(Label::new(translate(cx, "Run a discovered Go, Maven or Gradle test task, or configure test_report in tasks.json. Other tasks keep their terminal output.")).color(Color::Muted))
                .into_any_element();
        };
        let runs = reports
            .iter()
            .enumerate()
            .map(|(index, report)| {
                Button::new(
                    ("test-run", index),
                    format!(
                        "{} · {}",
                        translate(cx, report.outcome.label()),
                        report.label
                    ),
                )
                .style(if index == self.selected_run {
                    ButtonStyle::Filled
                } else {
                    ButtonStyle::Subtle
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_run = index;
                    this.selected_case = None;
                    cx.notify();
                }))
            })
            .collect::<Vec<_>>();
        let passed = report
            .cases
            .iter()
            .filter(|case| case.outcome == TestOutcome::Passed)
            .count();
        let failed = report
            .cases
            .iter()
            .filter(|case| case.outcome == TestOutcome::Failed)
            .count();
        let skipped = report
            .cases
            .iter()
            .filter(|case| case.outcome == TestOutcome::Skipped)
            .count();
        let selected = self
            .selected_case
            .and_then(|index| report.cases.get(index))
            .cloned();
        let list_report = report.clone();
        let rows = uniform_list(
            "test-cases",
            report.cases.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let case = &list_report.cases[index];
                        h_flex()
                            .id(("test-case", index))
                            .w_full()
                            .h(px(28.))
                            .px_2()
                            .gap_2()
                            .when(this.selected_case == Some(index), |row| {
                                row.bg(cx.theme().colors().element_selected)
                            })
                            .hover(|row| row.bg(cx.theme().colors().element_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_case = Some(index);
                                cx.notify();
                            }))
                            .child(
                                Label::new(translate(cx, case.outcome.label()))
                                    .color(outcome_color(case.outcome)),
                            )
                            .child(Label::new(format!("{} / {}", case.suite, case.name)).truncate())
                            .when_some(case.duration_ms, |row, duration| {
                                row.child(Label::new(format!("{duration} ms")).color(Color::Muted))
                            })
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0();

        h_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .child(
                v_flex()
                    .id("test-runs")
                    .w(px(240.))
                    .h_full()
                    .overflow_y_scroll()
                    .p_2()
                    .gap_1()
                    .children(runs),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p_3()
                    .gap_2()
                    .child(
                        Label::new(format!(
                            "{} — {passed} {}, {failed} {}, {skipped} {}",
                            translate(cx, report.outcome.label()),
                            translate(cx, "passed"),
                            translate(cx, "failed"),
                            translate(cx, "skipped")
                        ))
                        .color(outcome_color(report.outcome)),
                    )
                    .when_some(report.error.clone(), |view, error| {
                        view.child(Label::new(error).color(Color::Warning))
                    })
                    .child(rows)
                    .when_some(selected, |view, case| {
                        let search_root = report.cwd.clone();
                        let file = case.file.map(|file| {
                            report
                                .cwd
                                .as_ref()
                                .map(|cwd| cwd.join(&file))
                                .unwrap_or(file)
                        });
                        view.child(
                            v_flex()
                                .id("test-failure-detail")
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .gap_2()
                                .child(Label::new(case.name))
                                .when_some(file, |view, file| {
                                    view.child(
                                        Button::new(
                                            "open-test-source",
                                            translate(cx, "Open source"),
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                open_test_source(
                                                    &this.workspace,
                                                    file.clone(),
                                                    case.line,
                                                    search_root.clone(),
                                                    window,
                                                    cx,
                                                )
                                                .detach_and_notify_err(
                                                    this.workspace.clone(),
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                })
                                .child(Label::new(if case.message.is_empty() {
                                    translate(cx, "No additional test output").to_owned()
                                } else {
                                    case.message
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor::Editor;
    use gpui::TestAppContext;
    use project::FakeFs;
    use serde_json::json;
    use util::path;
    use workspace::MultiWorkspace;

    #[gpui::test]
    async fn test_report_source_navigation_uses_line_and_rejects_missing_files(
        cx: &mut TestAppContext,
    ) {
        crate::tests::init_test(cx);
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/reports"),
            json!({
                "folder with spaces": {"test_sample.py": "first\nsecond\nthird"},
                "module-one": {"src": {"test": {"java": {"demo": {
                    "MainTest.java": "first\nsecond\nthird"
                }}}}},
                "module-two": {"src": {"test": {"java": {"demo": {
                    "MainTest.java": "other\nsource"
                }}}}}
            }),
        )
        .await;
        let project = Project::test(fs, [path!("/reports").as_ref()], cx).await;
        let (multi_workspace, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = multi_workspace.read_with(cx, |workspace, _| workspace.workspace().clone());
        for line in [3, u32::MAX] {
            cx.update(|window, cx| {
                open_test_source(
                    &workspace.downgrade(),
                    PathBuf::from(path!("/reports/folder with spaces/test_sample.py")),
                    Some(line),
                    None,
                    window,
                    cx,
                )
            })
            .await
            .unwrap();
            let editor = workspace.read_with(cx, |workspace, cx| {
                workspace
                    .active_item(cx)
                    .unwrap()
                    .act_as::<Editor>(cx)
                    .unwrap()
            });
            let cursor = editor.update_in(cx, |editor, _, cx| {
                editor
                    .selections
                    .newest::<language::Point>(&editor.display_snapshot(cx))
                    .head()
            });
            assert_eq!(cursor, language::Point::new(2, 0));
        }
        let result = cx
            .update(|window, cx| {
                open_test_source(
                    &workspace.downgrade(),
                    PathBuf::from(path!("/reports/missing.py")),
                    Some(11),
                    None,
                    window,
                    cx,
                )
            })
            .await;
        assert!(result.is_err());
        cx.update(|window, cx| {
            open_test_source(
                &workspace.downgrade(),
                PathBuf::from(path!("/reports/module-one/demo/MainTest.java")),
                Some(3),
                Some(PathBuf::from(path!("/reports/module-one"))),
                window,
                cx,
            )
        })
        .await
        .unwrap();
        let editor = workspace.read_with(cx, |workspace, cx| {
            workspace
                .active_item(cx)
                .unwrap()
                .act_as::<Editor>(cx)
                .unwrap()
        });
        let cursor = editor.update_in(cx, |editor, _, cx| {
            editor
                .selections
                .newest::<language::Point>(&editor.display_snapshot(cx))
                .head()
        });
        assert_eq!(cursor, language::Point::new(2, 0));
        let ambiguous = cx
            .update(|window, cx| {
                open_test_source(
                    &workspace.downgrade(),
                    PathBuf::from(path!("/reports/demo/MainTest.java")),
                    Some(3),
                    Some(PathBuf::from(path!("/reports"))),
                    window,
                    cx,
                )
            })
            .await;
        assert!(ambiguous.is_err());
    }
}
