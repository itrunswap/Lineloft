use crate::focus_follows_mouse::FocusFollowsMouse as _;
use crate::persistence::model::DockData;
use crate::status_bar::HideStatusItem;
use crate::{DraggedDock, Event, ModalLayer, Pane, WorkspaceSettings};
use crate::{Workspace, status_bar::StatusItemView};
use anyhow::Context as _;
use client::proto;
use db::kvp::KeyValueStore;

use gpui::{
    Action, Anchor, AnyView, App, Axis, Context, Entity, EntityId, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, KeyContext, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement, Render, SharedString, StyleRefinement, Styled, Subscription, TaskExt,
    WeakEntity, Window, deferred, div, px,
};
use serde::{Deserialize, Serialize};
use settings::{Settings, SettingsStore, TerminalDockPosition};
use std::sync::Arc;
use ui::{
    ButtonLike, ContextMenu, CountBadge, Divider, DividerColor, IconButton, Tooltip, prelude::*,
    right_click_menu,
};
use util::ResultExt as _;

pub(crate) const RESIZE_HANDLE_SIZE: Pixels = px(6.);

pub enum PanelEvent {
    ZoomIn,
    ZoomOut,
    Activate,
    Close,
}

pub use proto::PanelId;

pub trait Panel: Focusable + EventEmitter<PanelEvent> + Render + Sized {
    fn persistent_name() -> &'static str;
    fn panel_key() -> &'static str;
    fn restore_tool_state(
        &mut self,
        _workspace_id: crate::WorkspaceId,
        _instance_id: &str,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
    /// The `Focusable::focus_handle` root identifies the panel's subtree for containment checks
    /// and must be tracked by the panel's root element. This method returns the handle that should
    /// receive focus when the panel is activated, such as a filter, commit, or message editor; it
    /// must be a focus-tree descendant of the root or containment checks such as Zen-mode auto-close
    /// and toggle-focus will misbehave.
    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.focus_handle(cx)
    }
    fn position(&self, window: &Window, cx: &App) -> DockPosition;
    fn position_is_valid(&self, position: DockPosition) -> bool;
    fn fleet_position_is_valid(&self, position: DockPosition) -> bool {
        self.position_is_valid(position)
    }
    fn set_position(&mut self, position: DockPosition, window: &mut Window, cx: &mut Context<Self>);
    fn default_size(&self, window: &Window, cx: &App) -> Pixels;
    fn min_size(&self, _window: &Window, _cx: &App) -> Option<Pixels> {
        None
    }
    fn initial_size_state(&self, _window: &Window, _cx: &App) -> PanelSizeState {
        PanelSizeState::default()
    }
    fn size_state_changed(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn supports_flexible_size(&self) -> bool {
        false
    }
    fn has_flexible_size(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn set_flexible_size(
        &mut self,
        _flexible: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }
    fn icon(&self, window: &Window, cx: &App) -> Option<ui::IconName>;
    fn icon_tooltip(&self, window: &Window, cx: &App) -> Option<&'static str>;
    fn toggle_action(&self) -> Box<dyn Action>;
    fn icon_label(&self, _window: &Window, _: &App) -> Option<String> {
        None
    }
    fn is_zoomed(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn starts_open(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn set_zoomed(&mut self, _zoomed: bool, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn set_active(&mut self, _active: bool, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn pane(&self) -> Option<Entity<Pane>> {
        None
    }
    fn tool_panes(&self) -> Vec<Entity<Pane>> {
        Vec::new()
    }
    fn remote_id() -> Option<proto::PanelId> {
        None
    }
    fn activation_priority(&self) -> u32;
    fn enabled(&self, _cx: &App) -> bool {
        true
    }
    fn is_agent_panel(&self) -> bool {
        false
    }
    /// Returns metadata describing how to hide this panel's button from the
    /// status bar by writing to user settings. Implementors should return
    /// `None` if the panel button cannot be hidden through settings.
    fn hide_button_setting(&self, _: &App) -> Option<HideStatusItem> {
        None
    }
}

pub trait PanelHandle: Send + Sync {
    fn panel_id(&self) -> EntityId;
    fn persistent_name(&self) -> &'static str;
    fn panel_key(&self) -> &'static str;
    fn instance_id(&self, cx: &App) -> String {
        crate::workbench_layout::panel_instance_id(self.panel_id(), cx)
            .unwrap_or(self.persistent_name())
            .to_string()
    }
    fn position(&self, window: &Window, cx: &App) -> DockPosition;
    fn position_is_valid(&self, position: DockPosition, cx: &App) -> bool;
    fn set_position(&self, position: DockPosition, window: &mut Window, cx: &mut App);
    fn is_zoomed(&self, window: &Window, cx: &App) -> bool;
    fn set_zoomed(&self, zoomed: bool, window: &mut Window, cx: &mut App);
    fn set_active(&self, active: bool, window: &mut Window, cx: &mut App);
    fn remote_id(&self) -> Option<proto::PanelId>;
    fn pane(&self, cx: &App) -> Option<Entity<Pane>>;
    fn tool_panes(&self, cx: &App) -> Vec<Entity<Pane>>;
    fn default_size(&self, window: &Window, cx: &App) -> Pixels;
    fn min_size(&self, window: &Window, cx: &App) -> Option<Pixels>;
    fn initial_size_state(&self, window: &Window, cx: &App) -> PanelSizeState;
    fn size_state_changed(&self, window: &mut Window, cx: &mut App);
    fn supports_flexible_size(&self, cx: &App) -> bool;
    fn has_flexible_size(&self, window: &Window, cx: &App) -> bool;
    fn set_flexible_size(&self, flexible: bool, window: &mut Window, cx: &mut App);
    fn icon(&self, window: &Window, cx: &App) -> Option<ui::IconName>;
    fn icon_tooltip(&self, window: &Window, cx: &App) -> Option<&'static str>;
    fn toggle_action(&self, window: &Window, cx: &App) -> Box<dyn Action>;
    fn icon_label(&self, window: &Window, cx: &App) -> Option<String>;
    fn panel_focus_handle(&self, cx: &App) -> FocusHandle;
    /// See `Panel::activation_focus_handle`.
    fn activation_focus_handle(&self, cx: &App) -> FocusHandle;
    fn to_any(&self) -> AnyView;
    fn activation_priority(&self, cx: &App) -> u32;
    fn enabled(&self, cx: &App) -> bool;
    fn is_agent_panel(&self, cx: &App) -> bool;
    fn hide_button_setting(&self, cx: &App) -> Option<HideStatusItem>;
    fn move_to_next_position(&self, window: &mut Window, cx: &mut App) {
        let current_position = self.position(window, cx);
        let next_position = [
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ]
        .into_iter()
        .filter(|position| self.position_is_valid(*position, cx))
        .skip_while(|valid_position| *valid_position != current_position)
        .nth(1)
        .unwrap_or(DockPosition::Left);

        self.set_position(next_position, window, cx);
    }
}

impl<T> PanelHandle for Entity<T>
where
    T: Panel,
{
    fn tool_panes(&self, cx: &App) -> Vec<Entity<Pane>> {
        self.read(cx).tool_panes()
    }
    fn panel_id(&self) -> EntityId {
        Entity::entity_id(self)
    }

    fn persistent_name(&self) -> &'static str {
        T::persistent_name()
    }

    fn panel_key(&self) -> &'static str {
        T::panel_key()
    }

    fn position(&self, window: &Window, cx: &App) -> DockPosition {
        crate::workbench_layout::panel_position(self.entity_id(), cx)
            .unwrap_or_else(|| self.read(cx).position(window, cx))
    }

    fn position_is_valid(&self, position: DockPosition, cx: &App) -> bool {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            self.read(cx).fleet_position_is_valid(position)
        } else {
            self.read(cx).position_is_valid(position)
        }
    }

    fn set_position(&self, position: DockPosition, window: &mut Window, cx: &mut App) {
        if !PanelHandle::position_is_valid(self, position, cx) {
            return;
        }
        if crate::workbench_layout::set_panel_position(self.entity_id(), position, cx) {
            return;
        }
        self.update(cx, |this, cx| this.set_position(position, window, cx))
    }

    fn is_zoomed(&self, window: &Window, cx: &App) -> bool {
        self.read(cx).is_zoomed(window, cx)
    }

    fn set_zoomed(&self, zoomed: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_zoomed(zoomed, window, cx))
    }

    fn set_active(&self, active: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_active(active, window, cx))
    }

    fn pane(&self, cx: &App) -> Option<Entity<Pane>> {
        self.read(cx).pane()
    }

    fn remote_id(&self) -> Option<PanelId> {
        T::remote_id()
    }

    fn default_size(&self, window: &Window, cx: &App) -> Pixels {
        self.read(cx).default_size(window, cx)
    }

    fn min_size(&self, window: &Window, cx: &App) -> Option<Pixels> {
        self.read(cx).min_size(window, cx)
    }

    fn initial_size_state(&self, window: &Window, cx: &App) -> PanelSizeState {
        self.read(cx).initial_size_state(window, cx)
    }

    fn size_state_changed(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.size_state_changed(window, cx))
    }

    fn supports_flexible_size(&self, cx: &App) -> bool {
        self.read(cx).supports_flexible_size()
    }

    fn has_flexible_size(&self, window: &Window, cx: &App) -> bool {
        self.read(cx).has_flexible_size(window, cx)
    }

    fn set_flexible_size(&self, flexible: bool, window: &mut Window, cx: &mut App) {
        self.update(cx, |this, cx| this.set_flexible_size(flexible, window, cx))
    }

    fn icon(&self, window: &Window, cx: &App) -> Option<ui::IconName> {
        self.read(cx).icon(window, cx)
    }

    fn icon_tooltip(&self, window: &Window, cx: &App) -> Option<&'static str> {
        self.read(cx).icon_tooltip(window, cx)
    }

    fn toggle_action(&self, _: &Window, cx: &App) -> Box<dyn Action> {
        self.read(cx).toggle_action()
    }

    fn icon_label(&self, window: &Window, cx: &App) -> Option<String> {
        self.read(cx).icon_label(window, cx)
    }

    fn to_any(&self) -> AnyView {
        self.clone().into()
    }

    fn panel_focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).activation_focus_handle(cx)
    }

    fn activation_priority(&self, cx: &App) -> u32 {
        self.read(cx).activation_priority()
    }

    fn enabled(&self, cx: &App) -> bool {
        self.read(cx).enabled(cx)
    }

    fn is_agent_panel(&self, cx: &App) -> bool {
        self.read(cx).is_agent_panel()
    }

    fn hide_button_setting(&self, cx: &App) -> Option<HideStatusItem> {
        self.read(cx).hide_button_setting(cx)
    }
}

impl From<&dyn PanelHandle> for AnyView {
    fn from(val: &dyn PanelHandle) -> Self {
        val.to_any()
    }
}

/// A container with a fixed [`DockPosition`] adjacent to a certain widown edge.
/// Can contain multiple panels and show/hide itself with all contents.
pub struct Dock {
    position: DockPosition,
    panel_entries: Vec<PanelEntry>,
    workspace: WeakEntity<Workspace>,
    is_open: bool,
    active_panel_index: Option<usize>,
    fleet_extent: Pixels,
    fleet_transition: Option<(std::time::Instant, f32)>,
    fleet_resize_pressed: bool,
    fleet_group_ids: Vec<u32>,
    fleet_group_flexes: Arc<parking_lot::Mutex<Vec<f32>>>,
    fleet_group_bounds: Arc<parking_lot::Mutex<Vec<Option<gpui::Bounds<Pixels>>>>>,
    restored_region: Option<crate::workbench_layout::SavedToolRegion>,
    focus_handle: FocusHandle,
    restoration: DockRestoreState,
    zoom_layer_open: bool,
    modal_layer: Entity<ModalLayer>,
    _subscriptions: [Subscription; 2],
}

enum DockRestoreState {
    Restoring { pending: Option<DockData> },
    Finished,
}

impl DockRestoreState {
    fn pending(&self) -> Option<&DockData> {
        match self {
            Self::Restoring { pending } => pending.as_ref(),
            Self::Finished => None,
        }
    }

    fn discard_pending(&mut self) {
        if let Self::Restoring { pending } = self {
            *pending = None;
        }
    }
}

impl Focusable for Dock {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DockPosition {
    Left,
    Bottom,
    Right,
}

impl From<settings::DockPosition> for DockPosition {
    fn from(value: settings::DockPosition) -> Self {
        match value {
            settings::DockPosition::Left => Self::Left,
            settings::DockPosition::Bottom => Self::Bottom,
            settings::DockPosition::Right => Self::Right,
        }
    }
}

impl Into<settings::DockPosition> for DockPosition {
    fn into(self) -> settings::DockPosition {
        match self {
            Self::Left => settings::DockPosition::Left,
            Self::Bottom => settings::DockPosition::Bottom,
            Self::Right => settings::DockPosition::Right,
        }
    }
}

impl From<TerminalDockPosition> for DockPosition {
    fn from(value: TerminalDockPosition) -> Self {
        match value {
            TerminalDockPosition::Left => DockPosition::Left,
            TerminalDockPosition::Bottom => DockPosition::Bottom,
            TerminalDockPosition::Right => DockPosition::Right,
        }
    }
}

impl DockPosition {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Bottom => "Bottom",
            Self::Right => "Right",
        }
    }

    pub fn axis(&self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Bottom => Axis::Vertical,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelSizeState {
    pub size: Option<Pixels>,
    #[serde(default)]
    pub flex: Option<f32>,
}

struct PanelEntry {
    panel: Arc<dyn PanelHandle>,
    size_state: PanelSizeState,
    fleet_attached: bool,
    fleet_pinned: bool,
    fleet_group: u32,
    fleet_selected: bool,
    fleet_primary: bool,
    _subscriptions: [Subscription; 4],
}

pub struct PanelButtons {
    dock: Entity<Dock>,
    _settings_subscription: Subscription,
}

pub(crate) const PANEL_SIZE_STATE_KEY: &str = "dock_panel_size";

fn panel_uses_flexible_width(
    position: DockPosition,
    panel: &dyn PanelHandle,
    window: &Window,
    cx: &App,
) -> bool {
    position.axis() == Axis::Horizontal && panel.has_flexible_size(window, cx)
}

fn resize_panel_entry(
    position: DockPosition,
    entry: &mut PanelEntry,
    size: Option<Pixels>,
    flex: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> (&'static str, PanelSizeState) {
    let size = size.map(|size| size.max(RESIZE_HANDLE_SIZE).round());
    let uses_flexible_width = panel_uses_flexible_width(position, entry.panel.as_ref(), window, cx);
    if uses_flexible_width {
        entry.size_state.flex = flex;
    } else {
        entry.size_state.size = size;
    }
    entry.panel.size_state_changed(window, cx);
    (entry.panel.panel_key(), entry.size_state)
}

impl Dock {
    pub fn new(
        position: DockPosition,
        modal_layer: Entity<ModalLayer>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let focus_handle = cx.focus_handle();
        let workspace = cx.entity();
        let dock = cx.new(|cx| {
            cx.on_focus_in(&focus_handle, window, |_: &mut Dock, _, cx| cx.notify())
                .detach();
            cx.on_focus_out(&focus_handle, window, |_: &mut Dock, _, _, cx| cx.notify())
                .detach();
            let focus_subscription =
                cx.on_focus(&focus_handle, window, |dock: &mut Dock, window, cx| {
                    if let Some(active_entry) = dock.active_panel_entry() {
                        active_entry
                            .panel
                            .activation_focus_handle(cx)
                            .focus(window, cx)
                    }
                });
            let zoom_subscription = cx.subscribe(&workspace, |dock, workspace, e: &Event, cx| {
                if matches!(e, Event::ZoomChanged) {
                    let is_zoomed = workspace.read(cx).zoomed.is_some();
                    dock.zoom_layer_open = is_zoomed;
                }
            });
            Self {
                position,
                workspace: workspace.downgrade(),
                panel_entries: Default::default(),
                active_panel_index: None,
                fleet_extent: crate::workbench_layout::default_region_extent(position),
                fleet_transition: None,
                fleet_resize_pressed: false,
                fleet_group_ids: Vec::new(),
                fleet_group_flexes: Default::default(),
                fleet_group_bounds: Default::default(),
                restored_region: None,
                is_open: false,
                focus_handle: focus_handle.clone(),
                _subscriptions: [focus_subscription, zoom_subscription],
                restoration: DockRestoreState::Restoring { pending: None },
                zoom_layer_open: false,
                modal_layer,
            }
        });

        cx.on_focus_in(&focus_handle, window, {
            let dock = dock.downgrade();
            move |workspace, window, cx| {
                let Some(dock) = dock.upgrade() else {
                    return;
                };
                let Some(panel) = dock.read(cx).active_panel() else {
                    return;
                };
                if panel.is_zoomed(window, cx) {
                    workspace.zoomed = Some(panel.to_any().downgrade());
                    workspace.zoomed_position = Some(position);
                } else {
                    workspace.zoomed = None;
                    workspace.zoomed_position = None;
                }
                cx.emit(Event::ZoomChanged);
                workspace.dismiss_zoomed_items_to_reveal(Some(position), window, cx);
                workspace.update_active_view_for_followers(window, cx)
            }
        })
        .detach();

        cx.observe_in(&dock, window, move |workspace, dock, window, cx| {
            if dock.read(cx).is_open()
                && let Some(panel) = dock.read(cx).active_panel()
                && panel.is_zoomed(window, cx)
            {
                workspace.zoomed = Some(panel.to_any().downgrade());
                workspace.zoomed_position = Some(position);
                cx.emit(Event::ZoomChanged);
                return;
            }
            if workspace.zoomed_position == Some(position) {
                workspace.zoomed = None;
                workspace.zoomed_position = None;
                cx.emit(Event::ZoomChanged);
            }
        })
        .detach();

        dock
    }

    pub fn position(&self) -> DockPosition {
        self.position
    }

    pub(crate) fn restoration_finished(&self) -> bool {
        matches!(self.restoration, DockRestoreState::Finished)
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    fn resizable(&self, cx: &App) -> bool {
        !(self.zoom_layer_open || self.modal_layer.read(cx).has_active_modal())
    }

    pub fn panel<T: Panel>(&self) -> Option<Entity<T>> {
        self.panel_entries
            .iter()
            .filter(|entry| entry.fleet_primary)
            .find_map(|entry| entry.panel.to_any().downcast().ok())
    }

    pub fn panel_index_for_type<T: Panel>(&self) -> Option<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.fleet_primary && entry.panel.to_any().downcast::<T>().is_ok())
    }

    pub fn panel_index_for_persistent_name(&self, ui_name: &str, cx: &App) -> Option<usize> {
        self.panel_entries.iter().position(|entry| {
            entry.panel.instance_id(cx) == ui_name || entry.panel.persistent_name() == ui_name
        })
    }

    pub fn panel_index_for_proto_id(&self, panel_id: PanelId) -> Option<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.remote_id() == Some(panel_id))
    }

    pub fn panel_for_id(&self, panel_id: EntityId) -> Option<&Arc<dyn PanelHandle>> {
        self.panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == panel_id)
            .map(|entry| &entry.panel)
    }

    pub(crate) fn panel_index_for_id(&self, panel_id: EntityId) -> Option<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.panel_id() == panel_id)
    }

    pub fn first_enabled_panel_idx(&mut self, cx: &mut Context<Self>) -> anyhow::Result<usize> {
        self.panel_entries
            .iter()
            .position(|entry| entry.panel.enabled(cx))
            .with_context(|| {
                format!(
                    "Couldn't find any enabled panel for the {} dock.",
                    self.position.label()
                )
            })
    }

    fn active_panel_entry(&self) -> Option<&PanelEntry> {
        self.active_panel_index
            .and_then(|index| self.panel_entries.get(index))
    }

    fn active_panel_entry_mut(&mut self) -> Option<&mut PanelEntry> {
        self.active_panel_index
            .and_then(|index| self.panel_entries.get_mut(index))
    }

    pub fn active_panel_index(&self) -> Option<usize> {
        self.active_panel_index
    }

    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open != self.is_open {
            self.restoration.discard_pending();
        }
        self.set_open_internal(open, window, cx);
    }

    fn set_open_internal(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open != self.is_open {
            if settings::ActiveWorkbenchUi::is_fleet(cx)
                && matches!(self.restoration, DockRestoreState::Finished)
                && !cx.reduce_motion()
            {
                self.fleet_transition =
                    Some((std::time::Instant::now(), self.fleet_open_fraction()));
            } else {
                self.fleet_transition = None;
            }
            self.is_open = open;
            if !open {
                self.fleet_resize_pressed = false;
            }
            if settings::ActiveWorkbenchUi::is_fleet(cx) {
                self.update_fleet_panel_activity(window, cx);
            } else if let Some(active_panel) = self.active_panel_entry() {
                active_panel.panel.set_active(open, window, cx);
            }

            cx.notify();
        }
    }

    pub fn set_panel_zoomed(
        &mut self,
        panel: &AnyView,
        zoomed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for entry in &mut self.panel_entries {
            if entry.panel.panel_id() == panel.entity_id() {
                if zoomed != entry.panel.is_zoomed(window, cx) {
                    entry.panel.set_zoomed(zoomed, window, cx);
                }
            } else if entry.panel.is_zoomed(window, cx) {
                entry.panel.set_zoomed(false, window, cx);
            }
        }

        self.workspace
            .update(cx, |workspace, cx| {
                workspace.serialize_workspace(window, cx);
            })
            .ok();
        cx.notify();
    }

    pub fn zoom_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for entry in &mut self.panel_entries {
            if entry.panel.is_zoomed(window, cx) {
                entry.panel.set_zoomed(false, window, cx);
            }
        }
    }

    pub(crate) fn add_panel<T: Panel>(
        &mut self,
        panel: Entity<T>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let subscriptions =
            [
                cx.observe(&panel, |_, _, cx| cx.notify()),
                cx.observe_global_in::<SettingsStore>(window, {
                    let workspace = workspace.clone();
                    let panel = panel.clone();

                    move |this, window, cx| {
                        let new_position = PanelHandle::position(&panel, window, cx);
                        if new_position == this.position {
                            return;
                        }

                        let Ok(new_dock) = workspace.update(cx, |workspace, cx| {
                            if panel.is_zoomed(window, cx) {
                                workspace.zoomed_position = Some(new_position);
                            }
                            match new_position {
                                DockPosition::Left => &workspace.left_dock,
                                DockPosition::Bottom => &workspace.bottom_dock,
                                DockPosition::Right => &workspace.right_dock,
                            }
                            .clone()
                        }) else {
                            return;
                        };

                        let panel_id = Entity::entity_id(&panel);
                        let was_visible = this.is_open()
                            && this
                                .visible_panel()
                                .is_some_and(|active_panel| active_panel.panel_id() == panel_id);
                        let was_attached = this.panel_entries.iter().any(|entry| {
                            entry.panel.panel_id() == panel_id && entry.fleet_attached
                        });
                        let was_pinned = this
                            .panel_entries
                            .iter()
                            .any(|entry| entry.panel.panel_id() == panel_id && entry.fleet_pinned);
                        let size_state = this
                            .panel_entries
                            .iter()
                            .find(|entry| entry.panel.panel_id() == panel_id)
                            .map(|entry| entry.size_state)
                            .unwrap_or_default();

                        let previous_axis = this.position.axis();
                        let next_axis = new_position.axis();
                        let size_state = if previous_axis == next_axis {
                            size_state
                        } else {
                            PanelSizeState::default()
                        };

                        if !this.remove_panel(&panel, window, cx) {
                            // Panel was already moved from this dock
                            return;
                        }

                        new_dock.update(cx, |new_dock, cx| {
                            let index =
                                new_dock.add_panel(panel.clone(), workspace.clone(), window, cx);
                            new_dock.panel_entries[index].fleet_attached = was_attached;
                            new_dock.panel_entries[index].fleet_pinned = was_pinned;
                            new_dock.rebuild_fleet_groups();
                            if !settings::ActiveWorkbenchUi::is_fleet(cx)
                                && let Some(added_panel) = new_dock.panel_for_id(panel_id).cloned()
                            {
                                new_dock.set_panel_size_state(added_panel.as_ref(), size_state, cx);
                            }
                            if was_visible {
                                new_dock.set_open(true, window, cx);
                                new_dock.activate_panel(index, window, cx);
                            }
                        });

                        workspace
                            .update(cx, |workspace, cx| {
                                workspace.serialize_workspace(window, cx);
                            })
                            .ok();
                    }
                }),
                {
                    let panel = panel.clone();
                    let mut last_default_size = panel.read(cx).default_size(window, cx);

                    cx.observe_global_in::<SettingsStore>(window, move |this, window, cx| {
                        let default_size = panel.read(cx).default_size(window, cx);
                        if default_size == last_default_size {
                            return;
                        }
                        last_default_size = default_size;

                        let panel_id = Entity::entity_id(&panel);
                        if let Some(entry) = this
                            .panel_entries
                            .iter_mut()
                            .find(|entry| entry.panel.panel_id() == panel_id)
                        {
                            entry.size_state.size = None;
                            entry.panel.size_state_changed(window, cx);
                            cx.notify();
                        }
                    })
                },
                cx.subscribe_in(
                    &panel,
                    window,
                    move |this, panel, event, window, cx| match event {
                        PanelEvent::ZoomIn => {
                            this.set_panel_zoomed(&panel.to_any(), true, window, cx);
                            if !PanelHandle::panel_focus_handle(panel, cx)
                                .contains_focused(window, cx)
                            {
                                window.focus(&panel.read(cx).activation_focus_handle(cx), cx);
                            }
                            workspace
                                .update(cx, |workspace, cx| {
                                    workspace.zoomed = Some(panel.downgrade().into());
                                    workspace.zoomed_position =
                                        Some(PanelHandle::position(panel, window, cx));
                                    cx.emit(Event::ZoomChanged);
                                })
                                .ok();
                        }
                        PanelEvent::ZoomOut => {
                            this.set_panel_zoomed(&panel.to_any(), false, window, cx);
                            workspace
                                .update(cx, |workspace, cx| {
                                    if workspace.zoomed_position == Some(this.position) {
                                        workspace.zoomed = None;
                                        workspace.zoomed_position = None;
                                        cx.emit(Event::ZoomChanged);
                                    }
                                    cx.notify();
                                })
                                .ok();
                        }
                        PanelEvent::Activate => {
                            if let Some(ix) = this.panel_entries.iter().position(|entry| {
                                entry.panel.panel_id() == Entity::entity_id(panel)
                            }) {
                                this.set_open(true, window, cx);
                                this.activate_panel(ix, window, cx);
                                window.focus(&panel.read(cx).activation_focus_handle(cx), cx);
                            }
                        }
                        PanelEvent::Close => {
                            if settings::ActiveWorkbenchUi::is_fleet(cx) {
                                this.close_tool(panel.entity_id(), window, cx);
                            } else if this
                                .visible_panel()
                                .is_some_and(|p| p.panel_id() == Entity::entity_id(panel))
                            {
                                this.set_open(false, window, cx);
                            }
                        }
                    },
                ),
            ];

        let fleet = settings::ActiveWorkbenchUi::is_fleet(cx);
        let instance_id = PanelHandle::instance_id(&panel, cx);
        let index = if fleet {
            let rank = |id: &str| {
                self.restored_region
                    .as_ref()
                    .and_then(|region| region.panels.iter().position(|saved| saved.id == id))
                    .unwrap_or(usize::MAX)
            };
            let insertion_rank = rank(&instance_id);
            self.panel_entries
                .iter()
                .position(|entry| rank(&entry.panel.instance_id(cx)) > insertion_rank)
                .unwrap_or(self.panel_entries.len())
        } else {
            match self
                .panel_entries
                .binary_search_by_key(&panel.read(cx).activation_priority(), |entry| {
                    entry.panel.activation_priority(cx)
                }) {
                Ok(ix) => {
                    if cfg!(debug_assertions) && !settings::ActiveWorkbenchUi::is_fleet(cx) {
                        panic!(
                            "Panels `{}` and `{}` have the same activation priority. Each panel must have a unique priority so the status bar order is deterministic.",
                            T::panel_key(),
                            self.panel_entries[ix].panel.panel_key()
                        );
                    }
                    ix
                }
                Err(ix) => ix,
            }
        };
        if let Some(active_index) = self.active_panel_index.as_mut()
            && *active_index >= index
        {
            *active_index += 1;
        }
        let size_state = panel.read(cx).initial_size_state(window, cx);
        let instance_id = PanelHandle::instance_id(&panel, cx);
        let fleet_attached = self
            .restored_region
            .as_ref()
            .and_then(|region| region.panels.iter().find(|saved| saved.id == instance_id))
            .is_some_and(|saved| saved.attached);
        let fleet_pinned = self
            .restored_region
            .as_ref()
            .and_then(|region| region.panels.iter().find(|saved| saved.id == instance_id))
            .map_or_else(
                || {
                    crate::workbench_layout::is_primary_panel(panel.entity_id(), cx)
                        && T::persistent_name() == "Project Panel"
                },
                |saved| saved.pinned,
            );

        let saved = self
            .restored_region
            .as_ref()
            .and_then(|region| region.panels.iter().find(|saved| saved.id == instance_id));
        let fleet_group = saved.map_or_else(
            || {
                self.active_panel_entry()
                    .map_or(0, |entry| entry.fleet_group)
            },
            |saved| saved.group,
        );
        let fleet_selected = saved.is_some_and(|saved| saved.selected);

        self.panel_entries.insert(
            index,
            PanelEntry {
                panel: Arc::new(panel.clone()),
                size_state,
                fleet_attached,
                fleet_pinned,
                fleet_group,
                fleet_selected,
                fleet_primary: crate::workbench_layout::is_primary_panel(panel.entity_id(), cx),
                _subscriptions: subscriptions,
            },
        );

        self.rebuild_fleet_groups();

        self.replay_pending_serialized_state(window, cx);

        if panel.read(cx).starts_open(window, cx)
            && (!settings::ActiveWorkbenchUi::is_fleet(cx)
                || (self.restored_region.is_none()
                    && crate::workbench_layout::is_primary_panel(panel.entity_id(), cx)))
        {
            self.activate_panel_internal(index, window, cx);
            self.set_open_internal(true, window, cx);
        }

        cx.notify();
        index
    }

    pub(crate) fn restore_serialized_state(
        &mut self,
        serialized: DockData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &mut self.restoration {
            DockRestoreState::Restoring { pending } => {
                *pending = Some(serialized);
                self.replay_pending_serialized_state(window, cx);
            }
            DockRestoreState::Finished => {
                let active_panel_missing = serialized
                    .active_panel
                    .as_deref()
                    .filter(|_| serialized.visible || settings::ActiveWorkbenchUi::is_fleet(cx))
                    .is_some_and(|name| self.panel_index_for_persistent_name(name, cx).is_none());
                if !active_panel_missing {
                    self.apply_serialized_state(&serialized, window, cx);
                }
            }
        }
    }

    fn replay_pending_serialized_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(serialized) = self.restoration.pending().cloned() else {
            return;
        };
        let waiting_for_active_panel = serialized
            .active_panel
            .as_deref()
            .filter(|_| serialized.visible || settings::ActiveWorkbenchUi::is_fleet(cx))
            .is_some_and(|name| self.panel_index_for_persistent_name(name, cx).is_none());
        if waiting_for_active_panel {
            self.set_open_internal(serialized.visible, window, cx);
        } else {
            self.apply_serialized_state(&serialized, window, cx);
            self.restoration.discard_pending();
        }
    }

    fn apply_serialized_state(
        &mut self,
        serialized: &DockData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(active_panel) = serialized
            .active_panel
            .as_deref()
            .filter(|_| serialized.visible || settings::ActiveWorkbenchUi::is_fleet(cx))
            && let Some(idx) = self.panel_index_for_persistent_name(active_panel, cx)
        {
            if settings::ActiveWorkbenchUi::is_fleet(cx) && self.restored_region.is_none() {
                if let Some(size) = self.panel_entries[idx].size_state.size {
                    self.fleet_extent = size;
                }
            }
            self.activate_panel_internal(idx, window, cx);
        }
        if serialized.zoom
            && let Some(panel) = self.active_panel()
        {
            panel.set_zoomed(true, window, cx)
        }
        self.set_open_internal(serialized.visible, window, cx);
    }

    pub(crate) fn is_restoring(&self) -> bool {
        matches!(self.restoration, DockRestoreState::Restoring { .. })
    }

    pub(crate) fn finish_restoration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.restored_region.is_some() {
            // Panels arrive independently, so intermediate normalization must not
            // replace the saved proportions before all groups have registered.
            self.fleet_group_ids.clear();
            self.rebuild_fleet_groups();
            self.update_fleet_panel_activity(window, cx);
        }
        self.restoration = DockRestoreState::Finished;
        cx.notify();
    }

    pub fn remove_panel<T: Panel>(
        &mut self,
        panel: &Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.remove_panel_by_id(Entity::entity_id(panel), window, cx)
    }

    pub(crate) fn remove_panel_by_id(
        &mut self,
        panel_id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(panel_ix) = self
            .panel_entries
            .iter()
            .position(|entry| entry.panel.panel_id() == panel_id)
        {
            let was_active = self.active_panel_index == Some(panel_ix);
            let was_open = self.is_open;
            if let Some(active_panel_index) = self.active_panel_index.as_mut() {
                match panel_ix.cmp(active_panel_index) {
                    std::cmp::Ordering::Less => {
                        *active_panel_index -= 1;
                    }
                    std::cmp::Ordering::Equal => {
                        self.active_panel_index = None;
                        self.set_open(false, window, cx);
                    }
                    std::cmp::Ordering::Greater => {}
                }
            }

            self.panel_entries.remove(panel_ix);
            self.rebuild_fleet_groups();
            if was_active && settings::ActiveWorkbenchUi::is_fleet(cx) {
                if let Some(next) = self
                    .panel_entries
                    .iter()
                    .position(|entry| entry.fleet_attached && entry.panel.enabled(cx))
                {
                    self.activate_panel(next, window, cx);
                    self.set_open(was_open, window, cx);
                }
            }
            if settings::ActiveWorkbenchUi::is_fleet(cx) {
                self.update_fleet_panel_activity(window, cx);
            }
            cx.notify();

            true
        } else {
            false
        }
    }

    pub fn panels_len(&self) -> usize {
        self.panel_entries.len()
    }

    pub fn has_agent_panel(&self, cx: &App) -> bool {
        self.panel_entries
            .iter()
            .any(|entry| entry.panel.is_agent_panel(cx))
    }

    pub fn activate_panel(&mut self, panel_ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if Some(panel_ix) != self.active_panel_index {
            self.restoration.discard_pending();
        }
        self.activate_panel_internal(panel_ix, window, cx);
    }

    fn activate_panel_internal(
        &mut self,
        panel_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.panel_entries.get_mut(panel_ix) {
            entry.fleet_attached = true;
        } else {
            return;
        }
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            let group = self.panel_entries[panel_ix].fleet_group;
            for (index, entry) in self.panel_entries.iter_mut().enumerate() {
                if entry.fleet_group == group {
                    entry.fleet_selected = index == panel_ix;
                }
            }
            self.active_panel_index = Some(panel_ix);
            self.rebuild_fleet_groups();
            self.update_fleet_panel_activity(window, cx);
            cx.notify();
            return;
        }
        if Some(panel_ix) != self.active_panel_index {
            if let Some(active_panel) = self.active_panel_entry() {
                active_panel.panel.set_active(false, window, cx);
            }

            self.active_panel_index = Some(panel_ix);
            if let Some(active_panel) = self.active_panel_entry() {
                active_panel.panel.set_active(true, window, cx);
            }

            cx.notify();
        }
    }

    pub fn visible_panel(&self) -> Option<&Arc<dyn PanelHandle>> {
        let entry = self.visible_entry()?;
        Some(&entry.panel)
    }

    pub fn active_panel(&self) -> Option<&Arc<dyn PanelHandle>> {
        let panel_entry = self.active_panel_entry()?;
        Some(&panel_entry.panel)
    }

    fn visible_entry(&self) -> Option<&PanelEntry> {
        if self.is_open {
            self.active_panel_entry()
        } else {
            None
        }
    }

    pub fn zoomed_panel(&self, window: &Window, cx: &App) -> Option<Arc<dyn PanelHandle>> {
        let entry = self.visible_entry()?;
        if entry.panel.is_zoomed(window, cx) {
            Some(entry.panel.clone())
        } else {
            None
        }
    }

    /// Panel buttons focus this before dispatching their action. A zoomed panel isn't rendered
    /// inside its dock, so the dock's own handle would be outside the frame and the action dropped.
    pub(crate) fn panel_button_focus_handle(&self, window: &Window, cx: &App) -> FocusHandle {
        self.zoomed_panel(window, cx)
            .map(|panel| panel.panel_focus_handle(cx))
            .unwrap_or_else(|| self.focus_handle.clone())
    }

    pub fn active_panel_size(&self) -> Option<PanelSizeState> {
        if self.is_open {
            self.active_panel_entry().map(|entry| entry.size_state)
        } else {
            None
        }
    }

    pub fn stored_panel_size(
        &self,
        panel: &dyn PanelHandle,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        self.panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
            .map(|entry| {
                entry
                    .size_state
                    .size
                    .unwrap_or_else(|| entry.panel.default_size(window, cx))
            })
    }

    pub fn stored_panel_size_state(&self, panel: &dyn PanelHandle) -> Option<PanelSizeState> {
        self.panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
            .map(|entry| entry.size_state)
    }

    pub fn stored_active_panel_size(&self, window: &Window, cx: &App) -> Option<Pixels> {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            return self.is_open.then_some(self.fleet_extent);
        }
        if self.is_open {
            self.active_panel_entry().map(|entry| {
                entry
                    .size_state
                    .size
                    .unwrap_or_else(|| entry.panel.default_size(window, cx))
            })
        } else {
            None
        }
    }

    pub fn set_panel_size_state(
        &mut self,
        panel: &dyn PanelHandle,
        size_state: PanelSizeState,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(entry) = self
            .panel_entries
            .iter_mut()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
        {
            entry.size_state = size_state;
            if settings::ActiveWorkbenchUi::is_fleet(cx)
                && self.restored_region.is_none()
                && entry.fleet_attached
            {
                if let Some(size) = size_state.size {
                    self.fleet_extent = size;
                }
            }
            cx.notify();
            true
        } else {
            false
        }
    }

    pub fn toggle_panel_flexible_size(
        &mut self,
        panel: &dyn PanelHandle,
        current_size: Option<Pixels>,
        current_flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self
            .panel_entries
            .iter_mut()
            .find(|entry| entry.panel.panel_id() == panel.panel_id())
        else {
            return;
        };
        let currently_flexible = entry.panel.has_flexible_size(window, cx);
        if currently_flexible {
            entry.size_state.size = current_size;
        } else {
            entry.size_state.flex = current_flex;
        }
        let panel_key = entry.panel.panel_key();
        let size_state = entry.size_state;
        let workspace = self.workspace.clone();
        entry
            .panel
            .set_flexible_size(!currently_flexible, window, cx);
        entry.panel.size_state_changed(window, cx);
        cx.defer(move |cx| {
            if let Some(workspace) = workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    workspace.persist_panel_size_state(panel_key, size_state, cx);
                });
            }
        });
        cx.notify();
    }

    fn resize_active_panel(
        &mut self,
        size: Option<Pixels>,
        flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = self.position;
        if let Some(entry) = self.active_panel_entry_mut() {
            let (panel_key, size_state) =
                resize_panel_entry(position, entry, size, flex, window, cx);

            let workspace = self.workspace.clone();
            cx.defer(move |cx| {
                if let Some(workspace) = workspace.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        workspace.persist_panel_size_state(panel_key, size_state, cx);
                    });
                }
            });
            cx.notify();
        }
    }

    /// Resizes the active panel and, when this dock is included in
    /// `resize_all_panels_in_dock`, all panels using the same sizing mode.
    pub fn resize_panel_sizes(
        &mut self,
        size: Option<Pixels>,
        flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            if let Some(size) = size.filter(|size| size.as_f32().is_finite()) {
                self.fleet_extent = size.max(px(120.)).round();
                cx.notify();
            }
            return;
        }
        if self.should_resize_all_panels(cx) {
            self.resize_all_panels(size, flex, window, cx);
        } else {
            self.resize_active_panel(size, flex, window, cx);
        }
    }

    /// Resets the active panel and, when this dock is included in
    /// `resize_all_panels_in_dock`, all panels using the same sizing mode.
    pub fn reset_panel_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            self.fleet_extent = crate::workbench_layout::default_region_extent(self.position);
            cx.notify();
            return;
        }
        if self.should_resize_all_panels(cx) {
            self.reset_all_panel_sizes(window, cx);
        } else {
            self.reset_active_panel_size(window, cx);
        }
    }

    fn reset_active_panel_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = PanelSizeState::default();
        self.resize_active_panel(state.size, state.flex, window, cx);
    }

    fn reset_all_panel_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active_entry) = self.active_panel_entry() else {
            return;
        };
        let size =
            (!panel_uses_flexible_width(self.position, active_entry.panel.as_ref(), window, cx))
                .then(|| active_entry.panel.default_size(window, cx));
        self.resize_all_panels(size, None, window, cx);
    }

    fn should_resize_all_panels(&self, cx: &App) -> bool {
        WorkspaceSettings::get_global(cx)
            .resize_all_panels_in_dock
            .contains(&self.position)
    }

    fn resize_all_panels(
        &mut self,
        size: Option<Pixels>,
        flex: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active_panel_index) = self.active_panel_index else {
            return;
        };

        let active_panel_uses_flexible_width = {
            let Some(active_entry) = self.panel_entries.get(active_panel_index) else {
                return;
            };
            panel_uses_flexible_width(self.position, active_entry.panel.as_ref(), window, cx)
        };
        let mut size_states_to_persist = Vec::new();
        for entry in &mut self.panel_entries {
            if panel_uses_flexible_width(self.position, entry.panel.as_ref(), window, cx)
                == active_panel_uses_flexible_width
            {
                size_states_to_persist.push(resize_panel_entry(
                    self.position,
                    entry,
                    size,
                    flex,
                    window,
                    cx,
                ));
            }
        }

        let workspace = self.workspace.clone();
        cx.defer(move |cx| {
            if let Some(workspace) = workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    for (panel_key, size_state) in size_states_to_persist {
                        workspace.persist_panel_size_state(panel_key, size_state, cx);
                    }
                });
            }
        });

        cx.notify();
    }

    pub fn toggle_action(&self) -> Box<dyn Action> {
        match self.position {
            DockPosition::Left => crate::ToggleLeftDock.boxed_clone(),
            DockPosition::Bottom => crate::ToggleBottomDock.boxed_clone(),
            DockPosition::Right => crate::ToggleRightDock.boxed_clone(),
        }
    }

    fn dispatch_context(cx: &App) -> KeyContext {
        let mut dispatch_context = KeyContext::new_with_defaults(cx.platform_info().os);
        dispatch_context.add("Dock");

        dispatch_context
    }

    pub fn clamp_panel_size(&mut self, max_size: Pixels, window: &Window, cx: &mut Context<Self>) {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            // Fleet clamps the rendered extent, preserving the user's preferred size.
            return;
        }
        let max_size = (max_size - RESIZE_HANDLE_SIZE).abs();
        let mut clamped = false;
        for entry in &mut self.panel_entries {
            let uses_flexible_width =
                panel_uses_flexible_width(self.position, entry.panel.as_ref(), window, cx);
            if uses_flexible_width {
                continue;
            }

            let size = entry
                .size_state
                .size
                .unwrap_or_else(|| entry.panel.default_size(window, cx));
            if size > max_size {
                entry.size_state.size = Some(max_size.max(RESIZE_HANDLE_SIZE));
                clamped = true;
            }
        }
        if clamped {
            cx.notify();
        }
    }

    pub(crate) fn load_persisted_size_state(
        workspace: &Workspace,
        panel_key: &'static str,
        cx: &App,
    ) -> Option<PanelSizeState> {
        let workspace_id = workspace
            .database_id()
            .map(|id| i64::from(id).to_string())
            .or(workspace.session_id())?;
        let kvp = KeyValueStore::global(cx);
        let scope = kvp.scoped(PANEL_SIZE_STATE_KEY);
        scope
            .read(&crate::workbench_layout::panel_size_key(
                &workspace_id,
                panel_key,
                cx,
            ))
            .log_err()
            .flatten()
            .and_then(|json| serde_json::from_str::<PanelSizeState>(&json).log_err())
            .filter(|state| {
                state
                    .size
                    .is_none_or(|size| size.as_f32().is_finite() && size > px(0.))
                    && state.flex.is_none_or(|flex| flex.is_finite() && flex > 0.)
            })
    }

    pub(crate) fn fleet_open_fraction(&self) -> f32 {
        let target = if self.is_open { 1. } else { 0. };
        let Some((started, from)) = self.fleet_transition else {
            return target;
        };
        let t = (started.elapsed().as_secs_f32() / 0.16).min(1.);
        from + (target - from) * (1. - (1. - t).powi(3))
    }

    pub(crate) fn finish_fleet_transition(&mut self) {
        self.fleet_transition = None;
    }

    pub(crate) fn fleet_extent(&self) -> Pixels {
        self.fleet_extent
    }

    pub(crate) fn tool_panels(&self) -> impl Iterator<Item = (&Arc<dyn PanelHandle>, bool)> {
        self.panel_entries
            .iter()
            .map(|entry| (&entry.panel, entry.fleet_attached))
    }

    pub(crate) fn restore_tool_region(
        &mut self,
        region: crate::workbench_layout::SavedToolRegion,
        cx: &mut Context<Self>,
    ) {
        self.fleet_extent = px(region.extent);
        for entry in &mut self.panel_entries {
            let id = entry.panel.instance_id(cx);
            entry.fleet_attached = region
                .panels
                .iter()
                .find(|saved| saved.id == id)
                .is_some_and(|saved| saved.attached);
            entry.fleet_pinned = region
                .panels
                .iter()
                .find(|saved| saved.id == id)
                .is_none_or(|saved| saved.pinned);
            if let Some(saved) = region.panels.iter().find(|saved| saved.id == id) {
                entry.fleet_group = saved.group;
                entry.fleet_selected = saved.selected;
            }
        }
        self.restored_region = Some(region);
        self.fleet_group_ids.clear();
        self.rebuild_fleet_groups();
        cx.notify();
    }

    pub(crate) fn capture_tool_region(&self, cx: &App) -> crate::workbench_layout::SavedToolRegion {
        use crate::workbench_layout::{SavedToolPanel, SavedToolRegion};
        SavedToolRegion {
            position: self.position,
            extent: self.fleet_extent.as_f32(),
            group_sizes: self
                .fleet_group_ids
                .iter()
                .copied()
                .zip(self.fleet_group_flexes.lock().iter().copied())
                .collect(),
            panels: self
                .panel_entries
                .iter()
                .map(|entry| SavedToolPanel {
                    id: entry.panel.instance_id(cx),
                    kind: entry.panel.panel_key().to_string(),
                    primary: crate::workbench_layout::is_primary_panel(entry.panel.panel_id(), cx),
                    attached: entry.fleet_attached,
                    pinned: entry.fleet_pinned,
                    group: entry.fleet_group,
                    selected: entry.fleet_selected,
                })
                .collect(),
        }
    }

    pub(crate) fn close_tool(
        &mut self,
        panel_id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .panel_entries
            .iter()
            .position(|entry| entry.panel.panel_id() == panel_id)
        else {
            return;
        };
        let was_active = self.active_panel_index == Some(index);
        if let Some(entry) = self.panel_entries.get_mut(index) {
            entry.fleet_attached = false;
            entry.fleet_selected = false;
            entry.panel.set_active(false, window, cx);
            entry.panel.set_zoomed(false, window, cx);
        }
        if !crate::workbench_layout::is_primary_panel(panel_id, cx) {
            self.remove_panel_by_id(panel_id, window, cx);
        }
        if was_active {
            self.active_panel_index = None;
            let next = self
                .panel_entries
                .iter()
                .position(|entry| entry.fleet_attached && entry.panel.enabled(cx));
            if let Some(index) = next {
                self.activate_panel(index, window, cx);
                self.set_open(true, window, cx);
                if let Some(panel) = self.active_panel() {
                    panel.activation_focus_handle(cx).focus(window, cx);
                }
            } else {
                self.set_open(false, window, cx);
            }
        }
        self.rebuild_fleet_groups();
        self.update_fleet_panel_activity(window, cx);
        let workspace = self.workspace.clone();
        let needs_center_focus = was_active && self.active_panel_index.is_none();
        window.defer(cx, move |window, cx| {
            workspace
                .update(cx, |workspace, cx| {
                    if needs_center_focus {
                        workspace.focus_center_pane(window, cx);
                    }
                    workspace.serialize_workspace(window, cx);
                })
                .log_err();
        });
        cx.notify();
    }

    pub(crate) fn set_tool_pinned(
        &mut self,
        panel_id: EntityId,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self
            .panel_entries
            .iter_mut()
            .find(|entry| entry.panel.panel_id() == panel_id)
        {
            entry.fleet_pinned = pinned;
            self.persist_tool_layout(window, cx);
        }
    }

    pub(crate) fn move_tool_before(
        &mut self,
        panel_id: EntityId,
        before: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if panel_id == before || self.panel_index_for_id(before).is_none() {
            return;
        }
        let Some(source) = self.panel_index_for_id(panel_id) else {
            return;
        };
        let group = self
            .panel_entries
            .iter()
            .find(|entry| entry.panel.panel_id() == before)
            .map_or(0, |entry| entry.fleet_group);
        let mut entry = self.panel_entries.remove(source);
        entry.fleet_group = group;
        entry.fleet_selected = false;
        let destination = self
            .panel_index_for_id(before)
            .unwrap_or(self.panel_entries.len());
        self.panel_entries.insert(destination, entry);
        self.activate_panel(destination, window, cx);
        self.persist_tool_layout(window, cx);
    }

    fn update_fleet_panel_activity(&self, window: &mut Window, cx: &mut Context<Self>) {
        for entry in &self.panel_entries {
            entry.panel.set_active(
                self.is_open && entry.fleet_attached && entry.fleet_selected,
                window,
                cx,
            );
        }
    }

    fn rebuild_fleet_groups(&mut self) {
        let groups: std::collections::BTreeSet<_> = self
            .panel_entries
            .iter()
            .filter(|entry| entry.fleet_attached)
            .map(|entry| entry.fleet_group)
            .collect();
        let old_flexes = self.fleet_group_flexes.lock().clone();
        let mut flexes: Vec<_> = groups
            .iter()
            .map(|group| {
                self.fleet_group_ids
                    .iter()
                    .position(|id| id == group)
                    .and_then(|index| old_flexes.get(index).copied())
                    .or_else(|| {
                        self.restored_region
                            .as_ref()?
                            .group_sizes
                            .get(group)
                            .copied()
                    })
                    .unwrap_or(1.)
            })
            .collect();
        let total: f32 = flexes.iter().sum();
        let count = flexes.len() as f32;
        if total > 0. {
            for flex in &mut flexes {
                *flex *= count / total;
            }
        }
        self.fleet_group_ids = groups.into_iter().collect();
        *self.fleet_group_flexes.lock() = flexes;
        self.fleet_group_bounds
            .lock()
            .resize(self.fleet_group_ids.len(), None);
        for group in &self.fleet_group_ids {
            let selected = self
                .panel_entries
                .iter()
                .position(|entry| {
                    entry.fleet_group == *group && entry.fleet_attached && entry.fleet_selected
                })
                .or_else(|| {
                    self.panel_entries
                        .iter()
                        .position(|entry| entry.fleet_group == *group && entry.fleet_attached)
                });
            for (index, entry) in self
                .panel_entries
                .iter_mut()
                .enumerate()
                .filter(|(_, entry)| entry.fleet_group == *group)
            {
                entry.fleet_selected = Some(index) == selected;
            }
        }
    }

    pub(crate) fn split_tool_down(
        &mut self,
        panel_id: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.panel_index_for_id(panel_id) else {
            return;
        };
        let group = self.panel_entries[index].fleet_group;
        if self
            .panel_entries
            .iter()
            .filter(|entry| entry.fleet_attached && entry.fleet_group == group)
            .count()
            < 2
        {
            return;
        }
        let new_group = self
            .fleet_group_ids
            .last()
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        self.panel_entries[index].fleet_group = new_group;
        self.activate_panel(index, window, cx);
        self.persist_tool_layout(window, cx);
    }

    fn persist_tool_layout(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            workspace
                .update(cx, |workspace, cx| {
                    workspace.serialize_workspace(window, cx)
                })
                .log_err();
        });
        cx.notify();
    }

    fn render_fleet(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use crate::workbench_tools::DraggedTool;

        let root = div()
            .id("dock-panel")
            .key_context(Self::dispatch_context(cx))
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .relative();
        let fraction = self.fleet_open_fraction();
        if !self.is_open && fraction <= 0. {
            return root.into_any_element();
        }
        let position = self.position;
        let pressed = self.fleet_resize_pressed;
        let gutter = crate::workbench_layout::WorkbenchTokens::fleet(cx).gutter;
        let line_offset = (gutter - px(1.)) / 2.;
        let resize = div()
            .id("fleet-region-resize")
            .debug_selector(move || format!("fleet-region-resize-{}", position.label()).into())
            .group("fleet-resize-handle")
            .on_drag(DraggedDock(position), |dock, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| dock.clone())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|dock, _, _, cx| {
                    dock.fleet_resize_pressed = true;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|dock, _, _, cx| {
                    dock.fleet_resize_pressed = false;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|dock, event: &MouseUpEvent, window, cx| {
                    dock.fleet_resize_pressed = false;
                    cx.notify();
                    if event.click_count == 2 {
                        dock.reset_panel_sizes(window, cx);
                        let workspace = dock.workspace.clone();
                        window.defer(cx, move |window, cx| {
                            workspace
                                .update(cx, |workspace, cx| {
                                    workspace.serialize_workspace(window, cx)
                                })
                                .log_err();
                        });
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .debug_selector(move || {
                        format!("fleet-region-divider-{}", position.label()).into()
                    })
                    .absolute()
                    .bg(if pressed {
                        cx.theme().colors().border_focused
                    } else {
                        gpui::transparent_black()
                    })
                    .group_hover("fleet-resize-handle", |style| {
                        style.bg(if pressed {
                            cx.theme().colors().border_focused
                        } else {
                            cx.theme().colors().border
                        })
                    })
                    .group_drag_over::<DraggedDock>("fleet-resize-handle", |style| {
                        style.bg(cx.theme().colors().border_focused)
                    })
                    .map(|this| match position {
                        DockPosition::Left | DockPosition::Right => {
                            this.left(line_offset).top_0().w(px(1.)).h_full()
                        }
                        DockPosition::Bottom => this.top(line_offset).left_0().h(px(1.)).w_full(),
                    }),
            )
            .absolute()
            .occlude()
            .map(|this| match position {
                DockPosition::Left => this
                    .right(-gutter)
                    .top_0()
                    .h_full()
                    .w(gutter)
                    .cursor_col_resize(),
                DockPosition::Right => this
                    .left(-gutter)
                    .top_0()
                    .h_full()
                    .w(gutter)
                    .cursor_col_resize(),
                DockPosition::Bottom => this
                    .top(-gutter)
                    .left_0()
                    .w_full()
                    .h(gutter)
                    .cursor_row_resize(),
            });

        root.size_full()
            .rounded(px(8.))
            .bg(cx.theme().colors().panel_background)
            .on_action(cx.listener(|dock, _: &crate::CloseActiveItem, window, cx| {
                if let Some(panel) = dock.active_panel() {
                    if let Some(pane) = panel.pane(cx)
                        && let Some(item) = pane.read(cx).active_item()
                    {
                        let id = item.item_id();
                        pane.update(cx, |pane, cx| {
                            pane.close_item_by_id(id, crate::SaveIntent::Close, window, cx)
                        })
                        .detach_and_log_err(cx);
                    } else {
                        dock.close_tool(panel.panel_id(), window, cx);
                    }
                }
            }))
            .focus_follows_mouse(WorkspaceSettings::get_global(cx).focus_follows_mouse, cx)
            .on_drop(cx.listener(|dock, dragged: &DraggedTool, window, cx| {
                let workspace = dock.workspace.clone();
                let position = dock.position;
                let panel_id = dragged.panel.panel_id();
                window.defer(cx, move |window, cx| {
                    workspace
                        .update(cx, |workspace, cx| {
                            workspace.activate_tool(panel_id, Some(position), window, cx)
                        })
                        .log_err();
                });
            }))
            .drag_over::<DraggedTool>(|style, _, _, cx| style.bg(cx.theme().colors().element_hover))
            .map(|this| {
                if self.fleet_group_ids.is_empty() {
                    this.child(self.render_fleet_group(0, window, cx))
                } else {
                    this.child(
                        crate::pane_group::element::pane_axis(
                            Axis::Vertical,
                            self.fleet_group_ids.len(),
                            self.fleet_group_flexes.clone(),
                            self.fleet_group_bounds.clone(),
                            self.workspace.clone(),
                        )
                        .children(
                            self.fleet_group_ids
                                .iter()
                                .map(|group| self.render_fleet_group(*group, window, cx)),
                        ),
                    )
                }
            })
            .when(self.resizable(cx), |this| this.child(deferred(resize)))
            .into_any_element()
    }
    fn render_tool_pane_tabs(
        &self,
        panel_index: usize,
        panes: Vec<Entity<Pane>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &self.panel_entries[panel_index];
        let panel = entry.panel.clone();
        let selected_panel = entry.fleet_selected;
        let active_pane = panel.pane(cx);
        let tabs = panes
            .into_iter()
            .flat_map(|pane| {
                let tabs = pane
                    .read(cx)
                    .items()
                    .enumerate()
                    .map(|(index, item)| {
                        (
                            pane.clone(),
                            index,
                            item.item_id(),
                            item.tab_content_text(0, cx),
                            pane.read(cx).is_tab_pinned(index),
                            selected_panel
                                && active_pane.as_ref() == Some(&pane)
                                && pane.read(cx).active_item_index() == index,
                        )
                    })
                    .collect::<Vec<_>>();
                tabs
            })
            .collect::<Vec<_>>();
        h_flex().gap(px(4.)).children(tabs.into_iter().map(|(pane, index, id, title, pinned, selected)| {
            let focused = pane.read(cx).has_focus(window, cx) && window.is_window_active();
            let (background, border, foreground) = ui::WorkbenchStyle::tab_colors(selected, focused, cx);
            let close_pane = pane.clone();
            let pin_pane = pane.clone();
            let menu_panel = panel.clone();
            let position = self.position;
            let tab = h_flex().id(("fleet-terminal-tab", id))
                .h(ui::WorkbenchStyle::row_height(cx)).flex_none().rounded(px(4.)).border_1()
                .border_color(border).bg(background)
                .when(!selected, |this| this.hover(|this| this.bg(cx.theme().colors().ghost_element_hover)))
                .child(ButtonLike::new(("fleet-terminal-activate", id))
                    .style(ButtonStyle::Transparent).height((ui::WorkbenchStyle::row_height(cx) - px(2.)).into()).tab_index(0_isize)
                    .child(h_flex().gap_1().max_w(px(220.)).overflow_hidden()
                        .child(Icon::new(IconName::TerminalAlt).size(IconSize::XSmall))
                        .child(Label::new(title.clone()).color(Color::Custom(foreground)).size(LabelSize::Custom(crate::workbench_layout::WorkbenchTokens::label_size(cx))).single_line()))
                    .tooltip(Tooltip::text(title))
                    .on_click(cx.listener(move |dock, _, window, cx| {
                        dock.activate_panel(panel_index, window, cx);
                        pane.update(cx, |pane, cx| pane.activate_item(index, true, true, window, cx));
                    })))
                .when(!pinned, |this| {
                    let close_pane = close_pane.clone();
                    this.child(IconButton::new(("fleet-terminal-close", id), IconName::Close)
                        .width(ui::WorkbenchStyle::scaled(px(20.), cx)).height(ui::WorkbenchStyle::scaled(px(20.), cx)).icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text("Close Tool"))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            close_pane.update(cx, |pane, cx| pane.close_item_by_id(id, crate::SaveIntent::Close, window, cx))
                                .detach_and_log_err(cx);
                        }))
                });
            right_click_menu(("fleet-terminal-context", id)).menu(move |window, cx| {
                ContextMenu::build(window, cx, |mut menu, _, cx| {
                    let close_pane = close_pane.clone();
                    let pin_pane = pin_pane.clone();
                    menu = menu.entry("Close", None, move |window, cx| {
                        close_pane.update(cx, |pane, cx| pane.close_item_by_id(id, crate::SaveIntent::Close, window, cx)).detach_and_log_err(cx);
                    }).entry(if pinned { "Unpin" } else { "Pin" }, None, move |window, cx| {
                        pin_pane.update(cx, |pane, cx| {
                            let index = pane.items().position(|item| item.item_id() == id);
                            if let Some(index) = index {
                                if pinned { pane.unpin_tab_at(index, window, cx); }
                                else { pane.pin_tab_at(index, window, cx); }
                            }
                        });
                    }).separator();
                    for target in [DockPosition::Left, DockPosition::Bottom, DockPosition::Right] {
                        if target != position && menu_panel.position_is_valid(target, cx) {
                            let panel = menu_panel.clone();
                            menu = menu.entry(format!("Move to {} Panel", target.label()), None,
                                move |window, cx| panel.set_position(target, window, cx));
                        }
                    }
                    menu
                }).into()
            }).trigger(move |_, _, _| tab)
        })).into_any_element()
    }

    fn render_fleet_group(
        &self,
        group: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::workbench_layout::WorkbenchTokens;
        use crate::workbench_tools::{DraggedTool, ToolSelector, tool_label};
        use ui::{PopoverMenu, right_click_menu};
        let position = self.position;
        let workspace = self.workspace.clone();
        let dock = cx.weak_entity();
        let active_index = self.panel_entries.iter().position(|entry| {
            entry.fleet_attached
                && entry.fleet_group == group
                && entry.fleet_selected
                && entry.panel.enabled(cx)
        });
        let active = active_index
            .and_then(|index| self.panel_entries.get(index))
            .map(|entry| entry.panel.clone());
        let menu = move |window: &mut Window, cx: &mut App| {
            if let Some(index) = active_index {
                dock.update(cx, |dock, cx| dock.activate_panel(index, window, cx))
                    .log_err();
            }
            Some(cx.new(|cx| ToolSelector::new(workspace.clone(), Some(position), window, cx)))
        };
        v_flex().id(("fleet-tool-group", group as usize))
            .debug_selector(move || format!("fleet-tool-group-{}-{group}", position.label()).into())
            .size_full().min_h_0().overflow_hidden()
            .when_some(active, |this, panel| {
                this.child(
                    h_flex().h(ui::WorkbenchStyle::scaled(px(40.), cx)).flex_none().gap(px(4.)).px(px(6.))
                        .child(h_flex().id("fleet-tool-tabs").min_w_0().gap(px(4.)).overflow_x_scroll().children(
                            self.panel_entries.iter().enumerate().filter(|(_, entry)| entry.fleet_attached && entry.fleet_group == group && entry.panel.enabled(cx)).collect::<Vec<_>>().into_iter().map(|(index, entry)| {
                                let panel = entry.panel.clone();
                                let panes = panel.tool_panes(cx);
                                if panes.iter().any(|pane| pane.read(cx).items_len() > 0) {
                                    return self.render_tool_pane_tabs(index, panes, window, cx);
                                }
                                let panel_id = panel.panel_id();
                                let label = tool_label(panel.persistent_name());
                                let selected = entry.fleet_selected;
                                let focused = panel.activation_focus_handle(cx).contains_focused(window, cx) && window.is_window_active();
                                let (background, border, foreground) = ui::WorkbenchStyle::tab_colors(selected, focused, cx);
                                let pinned = entry.fleet_pinned;
                                let can_split = self.panel_entries.iter().filter(|entry| entry.fleet_attached && entry.fleet_group == group).count() > 1;
                                let menu_dock = cx.weak_entity();
                                let menu_panel = panel.clone();
                                let tab = div().id(("fleet-tool-tab-drag", panel_id))
                                        .flex_none()
                                        .on_drop(cx.listener(move |dock, dragged: &DraggedTool, window, cx| {
                                            let source = dragged.panel.panel_id();
                                            if dock.panel_index_for_id(source).is_some() {
                                                dock.move_tool_before(source, panel_id, window, cx);
                                                cx.stop_propagation();
                                            }
                                        }))
                                        .on_drag(DraggedTool { panel }, |drag, _, _, cx| {
                                            cx.stop_propagation();
                                            cx.new(|_| drag.clone())
                                        })
                                        .child(h_flex().id(("fleet-tool-tab-surface", panel_id))
                                            .debug_selector(move || format!("fleet-tool-tab-{}-{index}", position.label()).into())
                                            .h(ui::WorkbenchStyle::row_height(cx)).flex_none().rounded(px(4.))
                                            .border_1().border_color(border).bg(background)
                                            .when(!selected, |this| this.hover(|this| this.bg(cx.theme().colors().ghost_element_hover)))
                                            .child(ButtonLike::new(("fleet-tool-tab", panel_id))
                                                .style(ButtonStyle::Transparent).height((ui::WorkbenchStyle::row_height(cx) - px(2.)).into()).tab_index(0_isize)
                                                .child(div().px(px(2.)).child(Label::new(label).color(Color::Custom(foreground)).size(LabelSize::Custom(WorkbenchTokens::label_size(cx))).single_line()))
                                                .on_click(cx.listener(move |dock, _, window, cx| {
                                                    dock.activate_panel(index, window, cx);
                                                    if let Some(panel) = dock.active_panel() {
                                                        panel.activation_focus_handle(cx).focus(window, cx);
                                                    }
                                                    let workspace = dock.workspace.clone();
                                                    window.defer(cx, move |window, cx| {
                                                        workspace.update(cx, |workspace, cx| workspace.serialize_workspace(window, cx)).log_err();
                                                    });
                                                })))
                                            .when(!pinned, |this| this.child(div().debug_selector(move || format!("fleet-tool-close-{}-{index}", position.label()).into()).child(IconButton::new(("fleet-tool-close", panel_id), IconName::Close)
                                                .width(ui::WorkbenchStyle::scaled(px(20.), cx)).height(ui::WorkbenchStyle::scaled(px(20.), cx))
                                                .icon_size(IconSize::XSmall).tooltip(Tooltip::text("Close Tool"))
                                                .on_click(cx.listener(move |dock, _, window, cx| {
                                                    cx.stop_propagation();
                                                    dock.close_tool(panel_id, window, cx);
                                                }))))));
                                right_click_menu(("fleet-tool-context", panel_id))
                                    .menu(move |window, cx| {
                                        ContextMenu::build(window, cx, |mut menu, _, cx| {
                                            let close_dock = menu_dock.clone();
                                            let pin_dock = menu_dock.clone();
                                            let split_dock = menu_dock.clone();
                                            let close_others_dock = menu_dock.clone();
                                            menu = menu.entry("Close", None, move |window, cx| {
                                                close_dock.update(cx, |dock, cx| dock.close_tool(panel_id, window, cx)).log_err();
                                            }).separator()
                                            .when(can_split, |menu| menu.entry("Split Down", None, move |window, cx| {
                                                split_dock.update(cx, |dock, cx| dock.split_tool_down(panel_id, window, cx)).log_err();
                                            }))
                                            .entry("Close Other Unpinned Tools", None, move |window, cx| {
                                                close_others_dock.update(cx, |dock, cx| {
                                                    let ids = dock.panel_entries.iter().filter(|entry| entry.fleet_attached && entry.fleet_group == group && !entry.fleet_pinned && entry.panel.panel_id() != panel_id).map(|entry| entry.panel.panel_id()).collect::<Vec<_>>();
                                                    for id in ids { dock.close_tool(id, window, cx); }
                                                }).log_err();
                                            })
                                            .entry(if pinned { "Unpin" } else { "Pin" }, None, move |window, cx| {
                                                pin_dock.update(cx, |dock, cx| dock.set_tool_pinned(panel_id, !pinned, window, cx)).log_err();
                                            }).separator();
                                            for target in [DockPosition::Left, DockPosition::Bottom, DockPosition::Right] {
                                                if menu_panel.position_is_valid(target, cx) && target != position {
                                                    let panel = menu_panel.clone();
                                                    menu = menu.entry(format!("Move to {} Panel", target.label()), None, move |window, cx| panel.set_position(target, window, cx));
                                                }
                                            }
                                            menu
                                        }).into()
                                    })
                                    .trigger(move |_, _, _| tab).into_any_element()
                            })
                        ))
                        .child(PopoverMenu::new(("add-fleet-tool", group as usize)).menu(menu.clone())
                            .trigger(IconButton::new("add-tool", IconName::Plus).width(ui::WorkbenchStyle::row_height(cx)).height(ui::WorkbenchStyle::row_height(cx)).icon_size(IconSize::Small).tooltip(Tooltip::text("Open Tool"))))
                ).child(div().flex_1().min_h_0().min_w_0().overflow_hidden().child(panel.to_any()))
            })
            .when(active_index.is_none(), |this| {
                let icon = match position {
                    DockPosition::Left => IconName::PanelLeft,
                    DockPosition::Bottom => IconName::PanelBottom,
                    DockPosition::Right => IconName::PanelRight,
                };
                this.child(v_flex().size_full().justify_center().items_center().p_6()
                    .child(v_flex().max_w(px(if position == DockPosition::Bottom { 360. } else { 252. })).w_full().gap_2()
                        .child(Icon::new(icon).size(IconSize::Custom(rems_from_px(24_f32))))
                        .child(Label::new(format!("{} Panel", position.label())).weight(FontWeight::SEMIBOLD))
                        .child(Label::new("Open new tool or drag-n-drop tool from other panels").size(LabelSize::Small).color(Color::Muted))
                        .child(h_flex().debug_selector(move || format!("open-tool-{}", position.label()).into()).child(PopoverMenu::new("open-fleet-tool").menu(menu)
                            .trigger(ButtonLike::new("open-tool").height(ui::WorkbenchStyle::scaled(px(24.), cx).into()).tab_index(0_isize)
                                .style(ButtonStyle::Outlined)
                                .child(h_flex().gap(px(4.)).px(px(2.))
                                    .child(Label::new("Open Tool").size(LabelSize::Custom(WorkbenchTokens::label_size(cx))))
                                    .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall))))))))
            })
            .into_any_element()
    }
}

impl Render for Dock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            return self.render_fleet(_window, cx);
        }
        let dispatch_context = Self::dispatch_context(cx);
        let element = if let Some(entry) = self.visible_entry() {
            let position = self.position;
            let create_resize_handle = || {
                let handle = div()
                    .id("resize-handle")
                    .on_drag(DraggedDock(position), |dock, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| dock.clone())
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|dock, e: &MouseUpEvent, window, cx| {
                            if e.click_count == 2 {
                                dock.reset_panel_sizes(window, cx);
                                dock.workspace
                                    .update(cx, |workspace, cx| {
                                        workspace.serialize_workspace(window, cx);
                                    })
                                    .ok();
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .occlude();
                match self.position() {
                    DockPosition::Left => deferred(
                        handle
                            .absolute()
                            .right(-RESIZE_HANDLE_SIZE / 2.)
                            .top(px(0.))
                            .h_full()
                            .w(RESIZE_HANDLE_SIZE)
                            .cursor_col_resize(),
                    ),
                    DockPosition::Bottom => deferred(
                        handle
                            .absolute()
                            .top(-RESIZE_HANDLE_SIZE / 2.)
                            .left(px(0.))
                            .w_full()
                            .h(RESIZE_HANDLE_SIZE)
                            .cursor_row_resize(),
                    ),
                    DockPosition::Right => deferred(
                        handle
                            .absolute()
                            .top(px(0.))
                            .left(-RESIZE_HANDLE_SIZE / 2.)
                            .h_full()
                            .w(RESIZE_HANDLE_SIZE)
                            .cursor_col_resize(),
                    ),
                }
            };

            div()
                .id("dock-panel")
                .key_context(dispatch_context)
                .track_focus(&self.focus_handle(cx))
                .focus_follows_mouse(WorkspaceSettings::get_global(cx).focus_follows_mouse, cx)
                .flex()
                .bg(cx.theme().colors().panel_background)
                .border_color(cx.theme().colors().border)
                .overflow_hidden()
                .map(|this| match self.position().axis() {
                    // Width and height are always set on the workspace wrapper in
                    // render_dock, so fill whatever space the wrapper provides.
                    Axis::Horizontal => this.w_full().h_full().flex_row(),
                    Axis::Vertical => this.h_full().w_full().flex_col(),
                })
                .map(|this| match self.position() {
                    DockPosition::Left => this.border_r_1(),
                    DockPosition::Right => this.border_l_1(),
                    DockPosition::Bottom => this.border_t_1(),
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .map(|this| match self.position().axis() {
                            Axis::Horizontal => this.w_full().h_full(),
                            Axis::Vertical => this.h_full().w_full(),
                        })
                        .child(
                            entry
                                .panel
                                .to_any()
                                .cached(StyleRefinement::default().v_flex().size_full()),
                        ),
                )
                .when(self.resizable(cx), |this| {
                    this.child(create_resize_handle())
                })
        } else {
            div()
                .id("dock-panel")
                .key_context(dispatch_context)
                .track_focus(&self.focus_handle(cx))
        };
        element.into_any_element()
    }
}

impl PanelButtons {
    pub fn new(dock: Entity<Dock>, cx: &mut Context<Self>) -> Self {
        cx.observe(&dock, |_, _, cx| cx.notify()).detach();
        let settings_subscription = cx.observe_global::<SettingsStore>(|_, cx| cx.notify());
        Self {
            dock,
            _settings_subscription: settings_subscription,
        }
    }
}

impl Render for PanelButtons {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dock = self.dock.read(cx);
        let active_index = dock.active_panel_index;
        let is_open = dock.is_open;
        let dock_position = dock.position;

        let (menu_anchor, menu_attach) = match dock.position {
            DockPosition::Left => (Anchor::BottomLeft, Anchor::TopLeft),
            DockPosition::Bottom | DockPosition::Right => (Anchor::BottomRight, Anchor::TopRight),
        };

        let dock_entity = self.dock.clone();
        let workspace = dock.workspace.clone();
        let mut buttons: Vec<_> = dock
            .panel_entries
            .iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                let icon = entry.panel.icon(window, cx)?;
                let icon_tooltip = entry
                    .panel
                    .icon_tooltip(window, cx)
                    .ok_or_else(|| {
                        anyhow::anyhow!("can't render a panel button without an icon tooltip")
                    })
                    .log_err()?;
                let name = entry.panel.persistent_name();
                let panel = entry.panel.clone();
                let supports_flexible = panel.supports_flexible_size(cx);
                let currently_flexible = panel.has_flexible_size(window, cx);
                let dock_for_menu = dock_entity.clone();
                let workspace_for_menu = workspace.clone();

                let is_active_button = Some(i) == active_index && is_open;
                let (action, tooltip) = if is_active_button {
                    let action = dock.toggle_action();

                    let tooltip: SharedString =
                        format!("Close {} Dock", dock.position.label()).into();

                    (action, tooltip)
                } else {
                    let action = entry.panel.toggle_action(window, cx);

                    (action, icon_tooltip.into())
                };

                let focus_handle = dock.panel_button_focus_handle(window, cx);
                let icon_label = entry.panel.icon_label(window, cx);

                Some(
                    right_click_menu(name)
                        .menu(move |window, cx| {
                            const POSITIONS: [DockPosition; 3] = [
                                DockPosition::Left,
                                DockPosition::Right,
                                DockPosition::Bottom,
                            ];

                            let panel_hide = panel.hide_button_setting(cx);
                            ContextMenu::build(window, cx, |mut menu, _, cx| {
                                let mut has_position_entries = false;
                                for position in POSITIONS {
                                    if panel.position_is_valid(position, cx) {
                                        let is_current = position == dock_position;
                                        let panel = panel.clone();
                                        menu = menu.toggleable_entry(
                                            format!("Dock {}", position.label()),
                                            is_current,
                                            IconPosition::Start,
                                            None,
                                            move |window, cx| {
                                                if !is_current {
                                                    panel.set_position(position, window, cx);
                                                }
                                            },
                                        );
                                        has_position_entries = true;
                                    }
                                }
                                if supports_flexible {
                                    if has_position_entries {
                                        menu = menu.separator();
                                    }
                                    let panel_for_flex = panel.clone();
                                    let dock_for_flex = dock_for_menu.clone();
                                    let workspace_for_flex = workspace_for_menu.clone();
                                    menu = menu.toggleable_entry(
                                        "Flex Width",
                                        currently_flexible,
                                        IconPosition::Start,
                                        None,
                                        move |window, cx| {
                                            if !currently_flexible {
                                                if let Some(ws) = workspace_for_flex.upgrade() {
                                                    ws.update(cx, |workspace, cx| {
                                                        workspace.toggle_dock_panel_flexible_size(
                                                            &dock_for_flex,
                                                            panel_for_flex.as_ref(),
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                }
                                            }
                                        },
                                    );
                                    let panel_for_fixed = panel.clone();
                                    let dock_for_fixed = dock_for_menu.clone();
                                    let workspace_for_fixed = workspace_for_menu.clone();
                                    menu = menu.toggleable_entry(
                                        "Fixed Width",
                                        !currently_flexible,
                                        IconPosition::Start,
                                        None,
                                        move |window, cx| {
                                            if currently_flexible {
                                                if let Some(ws) = workspace_for_fixed.upgrade() {
                                                    ws.update(cx, |workspace, cx| {
                                                        workspace.toggle_dock_panel_flexible_size(
                                                            &dock_for_fixed,
                                                            panel_for_fixed.as_ref(),
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                }
                                            }
                                        },
                                    );
                                }
                                if let Some(hide) = panel_hide {
                                    menu = crate::status_bar::add_hide_button_entry(
                                        menu.separator(),
                                        hide,
                                    );
                                }
                                menu
                            })
                        })
                        .anchor(menu_anchor)
                        .attach(menu_attach)
                        .trigger(move |is_active, _window, _cx| {
                            // Include active state in element ID to invalidate the cached
                            // tooltip when panel state changes (e.g., via keyboard shortcut)
                            let button = IconButton::new((name, is_active_button as u64), icon)
                                .icon_size(IconSize::Small)
                                .toggle_state(is_active_button)
                                .tab_index(0isize)
                                .aria_label(icon_tooltip)
                                .on_click({
                                    let action = action.boxed_clone();
                                    move |_, window, cx| {
                                        window.focus(&focus_handle, cx);
                                        window.dispatch_action(action.boxed_clone(), cx)
                                    }
                                })
                                .when(!is_active, |this| {
                                    this.tooltip(move |_window, cx| {
                                        Tooltip::for_action(tooltip.clone(), &*action, cx)
                                    })
                                });

                            div().relative().child(button).when_some(
                                icon_label
                                    .clone()
                                    .filter(|_| !is_active_button)
                                    .and_then(|label| label.parse::<usize>().ok()),
                                |this, count| this.child(CountBadge::new(count)),
                            )
                        }),
                )
            })
            .collect();

        if dock_position == DockPosition::Right {
            buttons.reverse();
        }

        let has_buttons = !buttons.is_empty();

        h_flex()
            .gap_1()
            .when(
                has_buttons
                    && (dock.position == DockPosition::Bottom
                        || dock.position == DockPosition::Right),
                |this| this.child(Divider::vertical().color(DividerColor::Border)),
            )
            .children(buttons)
            .when(has_buttons && dock.position == DockPosition::Left, |this| {
                this.child(Divider::vertical().color(DividerColor::Border))
            })
    }
}

impl StatusItemView for PanelButtons {
    fn set_active_pane_item(
        &mut self,
        _active_pane_item: Option<&dyn crate::ItemHandle>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        // Nothing to do, panel buttons don't depend on the active center item
    }

    fn hide_setting(&self, _: &App) -> Option<HideStatusItem> {
        // Panel buttons are hidden on a per-panel basis through each panel
        // button's own context menu.
        None
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod test {
    use super::*;
    use gpui::{App, Context, Window, actions, div};

    pub struct TestPanel {
        pub position: DockPosition,
        pub zoomed: bool,
        pub active: bool,
        pub focus_handle: FocusHandle,
        pub activation_focus_handle: Option<FocusHandle>,
        pub default_size: Pixels,
        pub flexible: bool,
        pub activation_priority: u32,
    }
    actions!(test_only, [ToggleTestPanel]);

    impl EventEmitter<PanelEvent> for TestPanel {}

    impl TestPanel {
        pub fn new(position: DockPosition, activation_priority: u32, cx: &mut App) -> Self {
            Self {
                position,
                zoomed: false,
                active: false,
                focus_handle: cx.focus_handle(),
                activation_focus_handle: None,
                default_size: px(300.),
                flexible: false,
                activation_priority,
            }
        }

        pub fn new_flexible(
            position: DockPosition,
            activation_priority: u32,
            cx: &mut App,
        ) -> Self {
            Self {
                flexible: true,
                ..Self::new(position, activation_priority, cx)
            }
        }

        pub fn new_with_activation_child(
            position: DockPosition,
            activation_priority: u32,
            cx: &mut App,
        ) -> Self {
            Self {
                activation_focus_handle: Some(cx.focus_handle()),
                ..Self::new(position, activation_priority, cx)
            }
        }
    }

    impl Render for TestPanel {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("test")
                .track_focus(&self.focus_handle(cx))
                .children(self.activation_focus_handle.iter().map(|focus_handle| {
                    div().id("test-activation-child").track_focus(focus_handle)
                }))
        }
    }

    impl Panel for TestPanel {
        fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
            self.activation_focus_handle
                .clone()
                .unwrap_or_else(|| self.focus_handle(cx))
        }

        fn persistent_name() -> &'static str {
            "TestPanel"
        }

        fn panel_key() -> &'static str {
            "TestPanel"
        }

        fn position(&self, _window: &Window, _: &App) -> super::DockPosition {
            self.position
        }

        fn position_is_valid(&self, _: super::DockPosition) -> bool {
            true
        }

        fn set_position(&mut self, position: DockPosition, _: &mut Window, cx: &mut Context<Self>) {
            self.position = position;
            cx.update_global::<SettingsStore, _>(|_, _| {});
        }

        fn default_size(&self, _window: &Window, _: &App) -> Pixels {
            self.default_size
        }

        fn initial_size_state(&self, _window: &Window, _: &App) -> PanelSizeState {
            PanelSizeState {
                size: None,
                flex: None,
            }
        }

        fn supports_flexible_size(&self) -> bool {
            self.flexible
        }

        fn has_flexible_size(&self, _window: &Window, _: &App) -> bool {
            self.flexible
        }

        fn set_flexible_size(
            &mut self,
            flexible: bool,
            _window: &mut Window,
            _cx: &mut Context<Self>,
        ) {
            self.flexible = flexible;
        }

        fn icon(&self, _window: &Window, _: &App) -> Option<ui::IconName> {
            None
        }

        fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
            None
        }

        fn toggle_action(&self) -> Box<dyn Action> {
            ToggleTestPanel.boxed_clone()
        }

        fn is_zoomed(&self, _window: &Window, _: &App) -> bool {
            self.zoomed
        }

        fn set_zoomed(&mut self, zoomed: bool, _window: &mut Window, _cx: &mut Context<Self>) {
            self.zoomed = zoomed;
        }

        fn set_active(&mut self, active: bool, _window: &mut Window, _cx: &mut Context<Self>) {
            self.active = active;
        }

        fn activation_priority(&self) -> u32 {
            self.activation_priority
        }
    }

    impl Focusable for TestPanel {
        fn focus_handle(&self, _cx: &App) -> FocusHandle {
            self.focus_handle.clone()
        }
    }
}
