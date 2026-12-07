use gpui::i18n::translate;
use gpui::{
    Action as _, App, AppContext as _, Entity, EventEmitter, FocusHandle, Focusable, Render,
    Subscription, WeakEntity, actions,
};
use project::{LspStore, project_settings::ProjectSettings, service_resources::ServiceGroup};
use settings::Settings as _;
use ui::{Button, ButtonStyle, Color, ContextMenu, Label, LabelCommon, ProgressBar, prelude::*};
use workspace::{Item, Workspace};

actions!(lsp_tool, [ShowServiceResources]);

pub(crate) fn resource_summary(
    menu: ContextMenu,
    store: WeakEntity<LspStore>,
    cx: &App,
) -> ContextMenu {
    let mut menu = menu.header(translate(cx, "Service Resources"));
    let Some(store) = store.upgrade() else {
        return menu;
    };
    let store = store.read(cx);
    let budget = ProjectSettings::get_global(cx)
        .global_lsp_settings
        .memory_budget_mb;
    let total = store.language_services_resident_bytes();
    let snapshots = store.service_snapshots(cx);
    let sampling = total.is_none()
        && store.as_local().is_some()
        && snapshots.iter().any(|service| {
            service.state == "Running"
                && service.resources.is_none()
                && service
                    .server_id
                    .and_then(|id| store.language_server_for_id(id))
                    .is_some_and(|server| server.process_id().is_some())
        });
    let bytes_label = |bytes: u64| format!("{:.1} MiB", bytes as f64 / 1_048_576.);
    let usage = total.map(bytes_label).unwrap_or_else(|| {
        translate(
            cx,
            if sampling {
                "Sampling memory…"
            } else {
                "Unavailable"
            },
        )
        .into()
    });
    let memory = translate(cx, "Language service memory");
    let usage = if budget > 0 {
        format!("{usage} / {budget} MiB")
    } else {
        usage
    };
    menu = menu.custom_row(move |_, cx| {
        v_flex()
            .min_w(px(220.))
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(Label::new(memory).size(LabelSize::Small))
                    .child(
                        Label::new(usage.clone())
                            .color(Color::Muted)
                            .size(LabelSize::Small),
                    ),
            )
            .when_some(total.filter(|_| budget > 0), |row, bytes| {
                row.child(ProgressBar::new(
                    "language-service-memory-budget",
                    (bytes as f64 / 1_048_576.) as f32,
                    budget as f32,
                    cx,
                ))
            })
            .into_any_element()
    });
    for snapshot in snapshots {
        let name = crate::lsp_button::service_name(&snapshot.key.name).to_owned();
        let memory = snapshot
            .resources
            .as_ref()
            .map(|sample| bytes_label(sample.resident_bytes))
            .unwrap_or_else(|| {
                let state = if snapshot.state == "Running" {
                    if sampling {
                        "Sampling memory…"
                    } else {
                        "Unavailable"
                    }
                } else {
                    snapshot.state
                };
                translate(cx, state).into()
            });
        menu = menu.custom_row(move |_, _| {
            h_flex()
                .justify_between()
                .gap_3()
                .child(Label::new(name.clone()).size(LabelSize::Small))
                .child(
                    Label::new(memory.clone())
                        .color(Color::Muted)
                        .size(LabelSize::Small),
                )
                .into_any_element()
        });
    }
    menu.separator().entry(
        translate(cx, "Detailed Service Resources…"),
        None,
        |window, cx| window.dispatch_action(ShowServiceResources.boxed_clone(), cx),
    )
}

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _, _| {
        workspace.register_action(|workspace, _: &ShowServiceResources, window, cx| {
            if let Some(item) = workspace.item_of_type::<ServiceResourcesView>(cx) {
                workspace.activate_item(&item, true, true, window, cx);
                return;
            }
            let store = workspace.project().read(cx).lsp_store();
            let view = cx.new(|cx| ServiceResourcesView {
                _subscription: cx.observe(&store, |_, _, cx| cx.notify()),
                store,
                focus_handle: cx.focus_handle(),
            });
            workspace.add_item_to_active_pane(Box::new(view), None, true, window, cx);
        });
    })
    .detach();
}

struct ServiceResourcesView {
    store: Entity<LspStore>,
    focus_handle: FocusHandle,
    _subscription: Subscription,
}
impl EventEmitter<()> for ServiceResourcesView {}
impl Focusable for ServiceResourcesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl Item for ServiceResourcesView {
    type Event = ();
    fn to_item_events(_: &(), _: &mut dyn FnMut(workspace::item::ItemEvent)) {}
    fn tab_content_text(&self, _: usize, cx: &App) -> SharedString {
        translate(cx, "Service Resources").into()
    }
    fn telemetry_event_text(&self) -> Option<&'static str> {
        None
    }
}

impl Render for ServiceResourcesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let remote = store.as_remote().is_some();
        let snapshots = store.service_snapshots(cx);
        let resident_bytes = store.language_services_resident_bytes();
        let total = resident_bytes
            .map(|bytes| format!("{:.1} MiB", bytes as f64 / 1_048_576.))
            .unwrap_or_else(|| translate(cx, "Unavailable").into());
        let budget = ProjectSettings::get_global(cx)
            .global_lsp_settings
            .memory_budget_mb;
        let groups = ServiceGroup::ALL
            .into_iter()
            .enumerate()
            .map(|(index, group)| {
                let enabled = store.service_group_enabled(group);
                let pinned = group.servers().iter().all(|name| {
                    store.language_service_is_pinned(&lsp::LanguageServerName::new_static(name))
                });
                h_flex()
                    .w_full()
                    .max_w(px(720.))
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().colors().element_background)
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Label::new(group.label())))
                    .child(
                        Button::new(
                            ("service-group", index),
                            if enabled {
                                translate(cx, "Disable")
                            } else {
                                translate(cx, "Enable")
                            },
                        )
                        .width(px(80.))
                        .disabled(remote)
                        .style(ButtonStyle::Filled)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.store.update(cx, |store, cx| {
                                store.set_service_group_enabled(group, !enabled, cx)
                            })
                        })),
                    )
                    .child(
                        Button::new(
                            ("service-group-pin", index),
                            if pinned {
                                translate(cx, "Allow idle sleep")
                            } else {
                                translate(cx, "Keep running")
                            },
                        )
                        .width(px(136.))
                        .disabled(remote)
                        .style(ButtonStyle::Filled)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.store.update(cx, |store, cx| {
                                for name in group.servers() {
                                    store.pin_language_service(
                                        lsp::LanguageServerName::new_static(name),
                                        !pinned,
                                        cx,
                                    );
                                }
                            })
                        })),
                    )
            })
            .collect::<Vec<_>>();
        v_flex().id("service-resources").size_full().overflow_y_scroll().p_4().gap_3().track_focus(&self.focus_handle)
            .child(Label::new(format!("{}: {total} · {} {budget} MiB", translate(cx, "Language services"), translate(cx, "budget"))))
            .when(budget > 0 && resident_bytes.is_some_and(|bytes| bytes > budget.saturating_mul(1_048_576)), |view| view.child(Label::new(translate(cx, "Memory budget exceeded. With idle sleep enabled, unused services can sleep after 30 seconds.")).color(Color::Warning)))
            .child(Label::new(translate(cx, "Resident memory includes each service's descendants and may include shared pages. This budget is advisory and does not include editor, terminal or debuggee memory.")).color(Color::Muted))
            .child(Label::new(translate(cx, "Group switches and Keep running apply to this workspace session. Use Settings for the persistent automatic-start and idle-timeout policy.")).color(Color::Muted))
            .when(remote, |view| view.child(Label::new(translate(cx, "Remote process accounting is unavailable on this client.")).color(Color::Warning)))
            .children(groups)
            .child(Label::new(translate(cx, "Gradle imports are disabled in the managed Java defaults. Enable them explicitly in Java settings; externally shared daemons are not owned or stopped by this page.")).color(Color::Muted))
            .when(snapshots.is_empty() && !remote, |view| view.child(Label::new(translate(cx, "No language service is running. Smart Mode prepares detected projects when their workspaces are trusted.")).color(Color::Muted)))
            .children(snapshots.into_iter().map(|snapshot| {
                let memory = snapshot.resources.as_ref().map(|sample| format!("{:.1} MiB · {} {} · PID {} · {} {}", sample.resident_bytes as f64 / 1_048_576., sample.processes.len(), translate(cx, "processes"), sample.root.pid, translate(cx, "started"), sample.root.started_at)).unwrap_or_else(|| translate(cx, "Process memory unavailable").into());
                v_flex().p_3().gap_1().rounded_md().bg(cx.theme().colors().element_background)
                    .child(Label::new(format!("{} · {} · {} {}", snapshot.key.name, translate(cx, snapshot.state), translate(cx, "worktree"), snapshot.key.worktree_id.to_proto())))
                    .child(Label::new(snapshot.reason).color(Color::Muted))
                    .child(Label::new(snapshot.advertised_capabilities.map(|capabilities| format!("{}: {}", translate(cx, "Server-advertised capabilities"), if capabilities.is_empty() { translate(cx, "None of the listed operations").into() } else { capabilities.into_iter().map(|name| translate(cx, name)).collect::<Vec<_>>().join(", ") })).unwrap_or_else(|| translate(cx, "Capabilities unavailable until initialization completes").into())).color(Color::Muted))
                    .child(Label::new(memory))
                    .when_some(snapshot.resources, |view, sample| view.child(Label::new(format!("{}: {}", translate(cx, "Owned process identities"), sample.processes.iter().map(|process| format!("{}@{}", process.pid, process.started_at)).collect::<Vec<_>>().join(", "))).color(Color::Muted)))
            }))
    }
}
