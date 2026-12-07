use std::sync::Arc;

use gpui::{
    App, Context, DismissEvent, Entity, EntityId, EventEmitter, FocusHandle, Focusable, Render,
    ScrollHandle, Subscription, Task, WeakEntity, Window, actions,
};
use ui::{ListItem, ListItemSpacing, prelude::*};
use ui_input::{ErasedEditorEvent, InputField};
use util::ResultExt;

use crate::{DockPosition, ModalView, Panel, PanelHandle, Workspace, workbench_layout};

actions!(
    workspace,
    [
        /// Opens the workbench tool selector.
        OpenTools,
        /// Searches symbols in the active editor from the workbench navigator.
        OpenFileSymbols,
    ]
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorkbenchNavigation {
    Files,
    ProjectSymbols,
    FileSymbols,
    Actions,
    Tools,
    TextSearch,
}

impl WorkbenchNavigation {
    fn is_goto(self) -> bool {
        matches!(self, Self::Files | Self::ProjectSymbols | Self::FileSymbols)
    }
}

pub fn navigation_bar(active: WorkbenchNavigation, cx: &App) -> impl IntoElement {
    v_flex()
        .flex_none()
        .child(
            h_flex().h(px(40.)).gap_1().px_2().children(
                [
                    (WorkbenchNavigation::Files, "Goto", "file_finder::Toggle"),
                    (
                        WorkbenchNavigation::Actions,
                        "Actions",
                        "command_palette::Toggle",
                    ),
                    (WorkbenchNavigation::Tools, "Tools", "workspace::OpenTools"),
                    (
                        WorkbenchNavigation::TextSearch,
                        "Text Search",
                        "text_finder::Toggle",
                    ),
                ]
                .into_iter()
                .map(|(kind, label, action_name)| {
                    navigation_button(
                        active,
                        kind,
                        label,
                        action_name,
                        active == kind || (kind == WorkbenchNavigation::Files && active.is_goto()),
                        cx,
                    )
                }),
            ),
        )
        .when(active.is_goto(), |this| {
            this.child(
                h_flex().h(px(36.)).gap_1().px_2().children(
                    [
                        (WorkbenchNavigation::Files, "Files", "file_finder::Toggle"),
                        (
                            WorkbenchNavigation::ProjectSymbols,
                            "Symbols",
                            "workspace::ToggleProjectSymbols",
                        ),
                        (
                            WorkbenchNavigation::FileSymbols,
                            "Symbols in File",
                            "workspace::OpenFileSymbols",
                        ),
                    ]
                    .into_iter()
                    .map(|(kind, label, action)| {
                        navigation_button(active, kind, label, action, active == kind, cx)
                    }),
                ),
            )
        })
}

fn navigation_button(
    active: WorkbenchNavigation,
    kind: WorkbenchNavigation,
    label: &'static str,
    action_name: &'static str,
    selected: bool,
    cx: &App,
) -> ui::ButtonLike {
    workbench_layout::selection_tab(label, gpui::i18n::translate(cx, label), selected, cx)
        .tab_index(0_isize)
        .on_click(move |_, window, cx| {
            if active != kind {
                if let Some(action) = cx.build_action(action_name, None).log_err() {
                    if let Some(multi_workspace) = window.root::<crate::MultiWorkspace>().flatten()
                    {
                        let workspace = multi_workspace.read(cx).workspace().clone();
                        if kind == WorkbenchNavigation::FileSymbols
                            && !workspace.read(cx).active_item(cx).is_some_and(|item| {
                                item.buffer_kind(cx) == crate::item::ItemBufferKind::Singleton
                            })
                        {
                            workspace.update(cx, |workspace, cx| {
                                workspace.show_toast(
                                    crate::Toast::new(
                                        crate::NotificationId::unique::<OpenFileSymbols>(),
                                        gpui::i18n::translate(
                                            cx,
                                            "Open a single file to search its symbols",
                                        ),
                                    ),
                                    cx,
                                )
                            });
                            return;
                        }
                        workspace
                            .read(cx)
                            .modal_layer
                            .clone()
                            .update(cx, |layer, _| layer.request_navigation(kind));
                    }
                    window.defer(cx, move |window, cx| window.dispatch_action(action, cx));
                }
            }
        })
}

type ToolFactory = Arc<
    dyn Fn(
        WeakEntity<Workspace>,
        String,
        DockPosition,
        bool,
        &mut Window,
        &mut App,
    ) -> Task<anyhow::Result<()>>,
>;

pub trait ToolViewKind: 'static {
    const NAME: &'static str;
    const ICON: IconName;
}

pub fn tool_empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    actions: Option<AnyElement>,
) -> ui::Div {
    v_flex()
        .size_full()
        .min_w_0()
        .justify_center()
        .items_center()
        .p_6()
        .child(
            v_flex()
                .w_full()
                .max_w(px(252.))
                .gap_2()
                .child(Icon::new(icon).size(IconSize::Custom(rems_from_px(24_f32))))
                .child(Label::new(title).weight(gpui::FontWeight::SEMIBOLD))
                .child(
                    Label::new(description)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .children(actions),
        )
}

pub struct ToolView<K: ToolViewKind> {
    view: gpui::AnyView,
    view_focus: gpui::FocusHandle,
    focus: gpui::FocusHandle,
    position: DockPosition,
    _kind: std::marker::PhantomData<K>,
}

impl<K: ToolViewKind> ToolView<K> {
    pub fn new<V: gpui::Render + gpui::Focusable>(
        view: Entity<V>,
        position: DockPosition,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            view_focus: view.focus_handle(cx),
            view: view.into(),
            focus: cx.focus_handle(),
            position,
            _kind: std::marker::PhantomData,
        }
    }
}

impl<K: ToolViewKind> gpui::Focusable for ToolView<K> {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}
impl<K: ToolViewKind> gpui::EventEmitter<crate::dock::PanelEvent> for ToolView<K> {}
impl<K: ToolViewKind> Panel for ToolView<K> {
    fn persistent_name() -> &'static str {
        K::NAME
    }
    fn panel_key() -> &'static str {
        K::NAME
    }
    fn position(&self, _: &Window, _: &App) -> DockPosition {
        self.position
    }
    fn position_is_valid(&self, _: DockPosition) -> bool {
        true
    }
    fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
        self.position = position;
        cx.notify();
    }
    fn default_size(&self, _: &Window, _: &App) -> Pixels {
        px(360.)
    }
    fn icon(&self, _: &Window, _: &App) -> Option<IconName> {
        Some(K::ICON)
    }
    fn icon_tooltip(&self, _: &Window, _: &App) -> Option<&'static str> {
        Some(K::NAME)
    }
    fn toggle_action(&self) -> Box<dyn gpui::Action> {
        Box::new(OpenTools)
    }
    fn activation_focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.view_focus.clone()
    }
    fn activation_priority(&self) -> u32 {
        10
    }
}
impl<K: ToolViewKind> gpui::Render for ToolView<K> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id(K::NAME)
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(self.view.clone())
    }
}

pub(crate) struct ToolRegistration {
    kind: &'static str,
    label: &'static str,
    icon: IconName,
    positions: &'static [DockPosition],
    create: ToolFactory,
}

pub(crate) fn tool_label(name: &'static str) -> &'static str {
    match name {
        "Project Panel" => "Files",
        "Outline Panel" => "Symbols",
        "Git Panel" | "GitPanel" => "Git",
        "Terminal Panel" | "TerminalPanel" => "Terminal",
        "Debug Panel" | "DebugPanel" => "Debug",
        "CollabPanel" => "Collaboration",
        "AgentPanel" => "AI Assistant",
        name => name,
    }
}

#[derive(Clone)]
pub(crate) struct DraggedTool {
    pub panel: Arc<dyn PanelHandle>,
}

impl Render for DraggedTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(cx.theme().colors().elevated_surface_background)
            .child(Label::new(gpui::i18n::translate(
                cx,
                tool_label(self.panel.persistent_name()),
            )))
    }
}

#[derive(Clone)]
enum ToolChoice {
    Existing(EntityId),
    New(&'static str),
}

#[derive(Clone)]
struct ToolRow {
    choice: ToolChoice,
    label: &'static str,
    icon: IconName,
    location: Option<DockPosition>,
    active: bool,
}

impl Workspace {
    pub fn tool_restoration_finished(&self, cx: &App) -> bool {
        self.all_docks()
            .iter()
            .all(|dock| dock.read(cx).restoration_finished())
    }

    pub fn panel_instances<T: Panel>(&self, cx: &App) -> Vec<Entity<T>> {
        self.all_docks()
            .into_iter()
            .flat_map(|dock| {
                dock.read(cx)
                    .tool_panels()
                    .filter_map(|(panel, _)| panel.to_any().downcast::<T>().ok())
            })
            .collect()
    }

    pub fn close_tool_panel(
        &mut self,
        panel_id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !settings::ActiveWorkbenchUi::is_fleet(cx) {
            return;
        }
        for dock in self.all_docks() {
            if dock.read(cx).panel_for_id(panel_id).is_some() {
                dock.update(cx, |dock, cx| dock.close_tool(panel_id, window, cx));
                break;
            }
        }
    }

    pub fn add_new_tool_panel<T: Panel>(
        &mut self,
        panel: Entity<T>,
        position: DockPosition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let instance_id = format!("{}:{}", T::panel_key(), uuid::Uuid::new_v4());
        self.add_tool_panel(panel, instance_id, position, true, window, cx)
    }

    pub fn register_tool_factory(
        &mut self,
        kind: &'static str,
        label: &'static str,
        icon: IconName,
        positions: &'static [DockPosition],
        create: impl Fn(
            WeakEntity<Workspace>,
            String,
            DockPosition,
            bool,
            &mut Window,
            &mut App,
        ) -> Task<anyhow::Result<()>>
        + 'static,
    ) {
        self.tool_registrations
            .retain(|registration| registration.kind != kind);
        self.tool_registrations.push(ToolRegistration {
            kind,
            label,
            icon,
            positions,
            create: Arc::new(create),
        });
    }

    pub fn add_tool_panel<T: Panel>(
        &mut self,
        panel: Entity<T>,
        instance_id: String,
        position: DockPosition,
        activate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            settings::ActiveWorkbenchUi::is_fleet(cx),
            "Tool instances require the Fleet workbench"
        );
        anyhow::ensure!(
            panel.read(cx).fleet_position_is_valid(position),
            "This tool does not support the requested region"
        );
        anyhow::ensure!(
            !instance_id.is_empty()
                && instance_id.len() <= 128
                && self.all_docks().iter().all(|dock| dock
                    .read(cx)
                    .tool_panels()
                    .all(|(panel, _)| panel.instance_id(cx) != instance_id)),
            "Tool instance identifier must be unique"
        );
        let workspace_id = self
            .database_id()
            .ok_or_else(|| anyhow::anyhow!("Workspace is not ready"))?;
        panel.update(cx, |panel, cx| {
            panel.restore_tool_state(workspace_id, &instance_id, window, cx);
        });
        workbench_layout::register_panel_instance(&panel, workspace_id, instance_id, position, cx);
        let panel_id = panel.entity_id();
        self.add_panel(panel, window, cx);
        if activate {
            self.activate_tool(panel_id, None, window, cx);
        }
        Ok(())
    }

    pub fn restore_tool_instances(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Task<anyhow::Result<()>>> {
        let Some(layout) = self.restored_tool_layout.as_ref() else {
            return Vec::new();
        };
        let mut tasks = Vec::new();
        for region in &layout.regions {
            for panel in region
                .panels
                .iter()
                .filter(|panel| !panel.primary && panel.attached)
            {
                if let Some(registration) = self.tool_registrations.iter().find(|registration| {
                    registration.kind == panel.kind
                        && registration.positions.contains(&region.position)
                }) {
                    tasks.push((registration.create)(
                        self.weak_self.clone(),
                        panel.id.clone(),
                        region.position,
                        false,
                        window,
                        cx,
                    ));
                } else {
                    log::warn!("Unable to restore workbench tool {}", panel.kind);
                }
            }
        }
        tasks
    }

    pub fn activate_tool(
        &mut self,
        panel_id: EntityId,
        target: Option<DockPosition>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = self
            .all_docks()
            .iter()
            .find_map(|dock| dock.read(cx).panel_for_id(panel_id).cloned());
        let Some(panel) = panel else {
            return;
        };
        if let Some(position) = target {
            if !panel.position_is_valid(position, cx) {
                return;
            }
            if panel.position(window, cx) != position {
                panel.set_position(position, window, cx);
                let workspace = self.weak_self.clone();
                window.defer(cx, move |window, cx| {
                    workspace
                        .update(cx, |workspace, cx| {
                            workspace.activate_tool(panel_id, None, window, cx)
                        })
                        .log_err();
                });
                return;
            }
        }
        self.reveal_tool(panel_id, true, window, cx);
    }

    pub fn reveal_tool(
        &mut self,
        panel_id: EntityId,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self
            .all_docks()
            .iter()
            .find_map(|dock| dock.read(cx).panel_for_id(panel_id).cloned())
        else {
            return;
        };
        let position = panel.position(window, cx);
        let dock = self.dock_at_position(position);
        dock.update(cx, |dock, cx| {
            if let Some(index) = dock.panel_index_for_id(panel_id) {
                dock.activate_panel(index, window, cx);
                dock.set_open(true, window, cx);
                if focus {
                    panel.activation_focus_handle(cx).focus(window, cx);
                }
            }
        });
        self.dismiss_zoomed_items_to_reveal(Some(position), window, cx);
        self.serialize_workspace(window, cx);
        cx.notify();
    }

    fn tool_rows(&self, target: Option<DockPosition>, window: &Window, cx: &App) -> Vec<ToolRow> {
        let mut active = Vec::new();
        let mut available = Vec::new();
        for dock in self.all_docks() {
            let dock = dock.read(cx);
            for (panel, attached) in dock.tool_panels() {
                if !panel.enabled(cx)
                    || target.is_some_and(|position| !panel.position_is_valid(position, cx))
                {
                    continue;
                }
                let registration = self
                    .tool_registrations
                    .iter()
                    .find(|registration| registration.kind == panel.panel_key());
                let icon = registration
                    .map(|registration| registration.icon)
                    .or_else(|| panel.icon(window, cx))
                    .unwrap_or(IconName::FileTree);
                if attached && target.is_none() {
                    active.push(ToolRow {
                        choice: ToolChoice::Existing(panel.panel_id()),
                        label: tool_label(panel.persistent_name()),
                        icon,
                        location: Some(dock.position()),
                        active: true,
                    });
                }
                if registration.is_none() && (!attached || target.is_some()) {
                    available.push(ToolRow {
                        choice: ToolChoice::Existing(panel.panel_id()),
                        label: tool_label(panel.persistent_name()),
                        icon,
                        location: attached.then_some(dock.position()),
                        active: false,
                    });
                }
            }
        }
        for registration in &self.tool_registrations {
            if target.is_none_or(|position| registration.positions.contains(&position)) {
                available.push(ToolRow {
                    choice: ToolChoice::New(registration.kind),
                    label: registration.label,
                    icon: registration.icon,
                    location: None,
                    active: false,
                });
            }
        }
        available.sort_by_key(|row| row.label);
        active.extend(available);
        active
    }

    fn select_tool(
        &mut self,
        choice: ToolChoice,
        target: Option<DockPosition>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let expand_first_tool = self.can_expand_first_tool(cx) && !self.can_hide_editor_area(cx);
        match choice {
            ToolChoice::Existing(panel_id) => {
                self.activate_tool(panel_id, target, window, cx);
                if expand_first_tool {
                    let workspace = self.weak_self.clone();
                    window.defer(cx, move |_, cx| {
                        workspace
                            .update(cx, |workspace, cx| workspace.expand_first_tool(cx))
                            .log_err();
                    });
                }
            }
            ToolChoice::New(kind) => {
                let Some(registration) = self
                    .tool_registrations
                    .iter()
                    .find(|registration| registration.kind == kind)
                else {
                    return;
                };
                let position = target.unwrap_or(DockPosition::Left);
                if !registration.positions.contains(&position) {
                    return;
                }
                let id = format!("{kind}:{}", uuid::Uuid::new_v4());
                let task =
                    (registration.create)(self.weak_self.clone(), id, position, true, window, cx);
                cx.spawn(async move |workspace, cx| match task.await {
                    Ok(()) if expand_first_tool => {
                        workspace
                            .update(cx, |workspace, cx| workspace.expand_first_tool(cx))
                            .log_err();
                    }
                    Ok(()) => {}
                    Err(error) => {
                        workspace
                            .update(cx, |workspace, cx| workspace.show_error(error, cx))
                            .log_err();
                    }
                })
                .detach();
            }
        }
    }

    pub fn open_tools(&mut self, _: &OpenTools, window: &mut Window, cx: &mut Context<Self>) {
        if !settings::ActiveWorkbenchUi::is_fleet(cx) {
            return;
        }
        let workspace = self.weak_self.clone();
        // Panel metadata can read the workspace (for example Terminal's icon).
        // Resolve it after the action releases the workspace's mutable lease.
        window.defer(cx, move |window, cx| {
            let Some(rows) = workspace
                .read_with(cx, |workspace, cx| workspace.tool_rows(None, window, cx))
                .log_err()
            else {
                return;
            };
            workspace
                .update(cx, |workspace, cx| {
                    let weak_workspace = workspace.weak_self.clone();
                    workspace.toggle_modal(window, cx, move |window, cx| {
                        ToolSelector::with_rows(weak_workspace, None, rows, window, cx)
                    });
                })
                .log_err();
        });
    }
}

pub(crate) struct ToolSelector {
    workspace: WeakEntity<Workspace>,
    target: Option<DockPosition>,
    input: Entity<InputField>,
    rows: Vec<ToolRow>,
    matches: Vec<usize>,
    selected: usize,
    scroll_handle: ScrollHandle,
    _input_subscription: Subscription,
    _language_subscription: Subscription,
}

impl ToolSelector {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        target: Option<DockPosition>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = workspace
            .read_with(cx, |workspace, cx| workspace.tool_rows(target, window, cx))
            .unwrap_or_default();
        Self::with_rows(workspace, target, rows, window, cx)
    }

    fn with_rows(
        workspace: WeakEntity<Workspace>,
        target: Option<DockPosition>,
        rows: Vec<ToolRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let placeholder = gpui::i18n::translate(cx, "Search tools");
            InputField::new(window, cx, placeholder)
                .start_icon(IconName::MagnifyingGlass)
                .label_min_width(px(0.))
        });
        let weak = cx.entity().downgrade();
        let editor = input.read(cx).editor().clone();
        let subscription = editor.subscribe(
            Box::new(move |event, _, cx| {
                if event == ErasedEditorEvent::BufferEdited {
                    weak.update(cx, |selector, cx| selector.update_matches(cx))
                        .log_err();
                }
            }),
            window,
            cx,
        );
        let matches = (0..rows.len()).collect();
        Self {
            workspace,
            target,
            input,
            rows,
            matches,
            selected: 0,
            scroll_handle: ScrollHandle::new(),
            _input_subscription: subscription,
            _language_subscription: cx.observe_global_in::<gpui::i18n::InterfaceLocale>(
                window,
                |this, window, cx| {
                    let editor = this.input.read(cx).editor().clone();
                    editor.set_placeholder_text(
                        gpui::i18n::translate(cx, "Search tools"),
                        window,
                        cx,
                    );
                },
            ),
        }
    }

    fn update_matches(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text(cx).to_lowercase();
        self.matches = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                row.label.to_lowercase().contains(query.trim())
                    || gpui::i18n::chinese_text(row.label)
                        .is_some_and(|label| label.contains(query.trim()))
            })
            .map(|(index, _)| index)
            .collect();
        self.selected = 0;
        self.scroll_handle.scroll_to_item(0);
        cx.notify();
    }

    fn move_selection(&mut self, forwards: bool, cx: &mut Context<Self>) {
        if !self.matches.is_empty() {
            self.selected = if forwards {
                (self.selected + 1) % self.matches.len()
            } else {
                (self.selected + self.matches.len() - 1) % self.matches.len()
            };
            self.scroll_handle.scroll_to_item(self.selected);
            cx.notify();
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .matches
            .get(self.selected)
            .and_then(|index| self.rows.get(*index))
            .cloned()
        else {
            return;
        };
        let workspace = self.workspace.clone();
        let target = self.target;
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| {
            workspace
                .update(cx, |workspace, cx| {
                    workspace.select_tool(row.choice, target, window, cx)
                })
                .log_err();
        });
    }
}

impl Focusable for ToolSelector {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}
impl EventEmitter<DismissEvent> for ToolSelector {}
impl ModalView for ToolSelector {
    fn workbench_navigation() -> Option<WorkbenchNavigation> {
        Some(WorkbenchNavigation::Tools)
    }
}

impl Render for ToolSelector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.target.is_some();
        let max_height = (window.viewport_size().height - px(160.))
            .max(px(120.))
            .min(px(if compact { 320. } else { 540. }));
        v_flex()
            .id("fleet-tools-picker")
            .debug_selector(|| "fleet-tools-picker".into())
            .key_context("Picker")
            .w(if compact {
                px(180.)
            } else {
                workbench_layout::WorkbenchTokens::navigation_width(window)
            })
            .max_w(window.viewport_size().width - px(32.))
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().colors().border)
            .bg(cx.theme().colors().elevated_surface_background)
            .shadow_lg()
            .when(compact, |this| {
                this.p(px(6.)).on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            })
            .gap_1()
            .on_action(
                cx.listener(|this, _: &menu::SelectNext, _, cx| this.move_selection(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.move_selection(false, cx)),
            )
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| this.confirm(window, cx)))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .when(!compact, |this| {
                this.child(navigation_bar(WorkbenchNavigation::Tools, cx))
            })
            .child(
                div()
                    .when(!compact, |this| this.px_2())
                    .child(self.input.clone()),
            )
            .child(
                v_flex()
                    .id("tool-results")
                    .when(!compact, |this| this.px_2().pb_2())
                    .max_h(max_height)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .when(self.matches.is_empty(), |this| {
                        this.child(Label::new(gpui::i18n::translate(cx, "No matching tools")).color(Color::Muted))
                    })
                    .children(
                        self.matches
                            .iter()
                            .enumerate()
                            .filter_map(|(index, row_index)| {
                                let row = self.rows.get(*row_index)?;
                                let previous_active = index
                                    .checked_sub(1)
                                    .and_then(|previous| self.matches.get(previous))
                                    .and_then(|previous| self.rows.get(*previous))
                                    .map(|row| row.active);
                                Some(
                                    v_flex()
                                        .when(
                                            !compact && previous_active != Some(row.active),
                                            |this| {
                                                this.child(
                                                    div().px_1().pt_2().pb_1().child(
                                                        Label::new(gpui::i18n::translate(cx, if row.active {
                                                            "Active"
                                                        } else {
                                                            "New"
                                                        }))
                                                        .size(LabelSize::Small)
                                                        .color(Color::Muted),
                                                    ),
                                                )
                                            },
                                        )
                                        .child(
                                            ListItem::new(("tool-result", index))
                                                .height(ui::WorkbenchStyle::picker_row_height(cx))
                                                .spacing(ListItemSpacing::Dense)
                                                .toggle_state(index == self.selected)
                                                .selection_background(cx.theme().colors().element_selection_background)
                                                .on_hover(cx.listener(move |this, hovered, _, cx| {
                                                    if *hovered && this.selected != index {
                                                        this.selected = index;
                                                        cx.notify();
                                                    }
                                                }))
                                                .start_slot(
                                                    Icon::new(row.icon).size(IconSize::Small),
                                                )
                                                .child(Label::new(gpui::i18n::translate(cx, row.label)).size(LabelSize::Custom(workbench_layout::WorkbenchTokens::label_size(cx))))
                                                .when_some(row.location, |this, position| {
                                                    this.end_slot(
                                                        Label::new(gpui::i18n::translate(cx, position.label()))
                                                            .size(LabelSize::Small)
                                                            .color(Color::Muted),
                                                    )
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.selected = index;
                                                        this.confirm(window, cx);
                                                    },
                                                )),
                                        ),
                                )
                            }),
                    ),
            )
    }
}
