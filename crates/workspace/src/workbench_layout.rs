use collections::HashMap;
use db::kvp::KeyValueStore;
use gpui::{
    App, AppContext, Context, Entity, EntityId, Focusable, Global, Hsla, Pixels, Rems, TaskExt,
    UpdateGlobal, Window, px,
};
use serde::{Deserialize, Serialize};
use settings::{ActiveWorkbenchUi, WorkbenchUi};
use theme::ActiveTheme;
use util::ResultExt;

use crate::{DockData, DockStructure, Workspace, WorkspaceId, dock::DockPosition};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditorArea {
    #[default]
    Automatic,
    Visible,
    Hidden,
}

pub fn status_label_size(cx: &App) -> ui::LabelSize {
    ui::WorkbenchStyle::label_size_or(ui::LabelSize::Small, cx)
}

pub fn selection_tab(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    selected: bool,
    cx: &App,
) -> ui::ButtonLike {
    use ui::prelude::*;

    let label = label.into();
    ui::ButtonLike::new(id)
        .style(ui::ButtonStyle::OutlinedCustom(if selected {
            ui::WorkbenchStyle::selected_button_border(cx)
        } else {
            gpui::transparent_black()
        }))
        .size(ui::ButtonSize::None)
        .height(ui::WorkbenchStyle::row_height(cx).into())
        .toggle_state(selected)
        .aria_label(label.clone())
        .child(
            h_flex()
                .h_full()
                .px(px(8.))
                .rounded(px(2.))
                .when(selected, |this| {
                    this.bg(ui::WorkbenchStyle::selected_button_background(cx))
                })
                .child(
                    Label::new(label)
                        .size(LabelSize::Custom(WorkbenchTokens::label_size(cx)))
                        .color(Color::Default)
                        .when(selected, |this| this.weight(gpui::FontWeight::SEMIBOLD))
                        .single_line(),
                ),
        )
}

pub(crate) fn default_fleet_docks() -> DockStructure {
    DockStructure {
        left: DockData {
            visible: true,
            active_panel: Some("Project Panel".into()),
            zoom: false,
        },
        ..DockStructure::default()
    }
}

#[derive(Default)]
struct PanelPlacements(HashMap<EntityId, PanelPlacement>);

struct PanelPlacement {
    key: String,
    position: crate::dock::DockPosition,
    instance_id: String,
    primary: bool,
}

impl Global for PanelPlacements {}

pub(crate) fn register_panel_placement<T: crate::Panel>(
    panel: &Entity<T>,
    workspace: WorkspaceId,
    window: &gpui::Window,
    cx: &mut App,
) {
    if !ActiveWorkbenchUi::is_fleet(cx) {
        return;
    }
    if panel_position(panel.entity_id(), cx).is_some() {
        return;
    }
    let key = format!(
        "workbench_panel_position:fleet:v1:{}:{}",
        i64::from(workspace),
        T::panel_key()
    );
    let saved_position = load_tool_layout(workspace, cx).and_then(|layout| {
        layout
            .regions
            .into_iter()
            .find(|region| {
                region
                    .panels
                    .iter()
                    .any(|saved| saved.primary && saved.kind == T::panel_key())
            })
            .map(|region| region.position)
    });
    let position = saved_position
        .or_else(|| {
            KeyValueStore::global(cx)
                .read_kvp(&key)
                .log_err()
                .flatten()
                .and_then(|value| match value.as_str() {
                    "left" => Some(crate::dock::DockPosition::Left),
                    "bottom" => Some(crate::dock::DockPosition::Bottom),
                    "right" => Some(crate::dock::DockPosition::Right),
                    _ => None,
                })
        })
        .filter(|position| panel.read(cx).fleet_position_is_valid(*position))
        .unwrap_or_else(|| {
            use crate::dock::DockPosition;
            let preferred = match T::persistent_name() {
                "Project Panel" | "Outline Panel" | "Git Panel" => DockPosition::Left,
                "Terminal Panel" | "Debug Panel" => DockPosition::Bottom,
                _ => panel.read(cx).position(window, cx),
            };
            if panel.read(cx).fleet_position_is_valid(preferred) {
                preferred
            } else {
                panel.read(cx).position(window, cx)
            }
        });
    let id = panel.entity_id();
    cx.default_global::<PanelPlacements>().0.insert(
        id,
        PanelPlacement {
            key,
            position,
            instance_id: T::panel_key().to_string(),
            primary: true,
        },
    );
    cx.observe_release(panel, move |_, cx| {
        cx.global_mut::<PanelPlacements>().0.remove(&id);
    })
    .detach();
}

pub(crate) fn register_panel_instance<T: crate::Panel>(
    panel: &Entity<T>,
    workspace: WorkspaceId,
    instance_id: String,
    position: crate::dock::DockPosition,
    cx: &mut App,
) {
    let id = panel.entity_id();
    let key = format!(
        "workbench_panel_position:fleet:v2:{}:{instance_id}",
        i64::from(workspace)
    );
    cx.default_global::<PanelPlacements>().0.insert(
        id,
        PanelPlacement {
            key,
            position,
            instance_id,
            primary: false,
        },
    );
    cx.observe_release(panel, move |_, cx| {
        cx.global_mut::<PanelPlacements>().0.remove(&id);
    })
    .detach();
}

pub(crate) fn panel_instance_id(id: EntityId, cx: &App) -> Option<&str> {
    Some(&cx.try_global::<PanelPlacements>()?.0.get(&id)?.instance_id)
}

pub(crate) fn is_primary_panel(id: EntityId, cx: &App) -> bool {
    cx.try_global::<PanelPlacements>()
        .and_then(|placements| placements.0.get(&id))
        .is_none_or(|placement| placement.primary)
}

pub(crate) fn panel_position(id: EntityId, cx: &App) -> Option<crate::dock::DockPosition> {
    cx.try_global::<PanelPlacements>()?
        .0
        .get(&id)
        .map(|placement| placement.position)
}

pub(crate) fn set_panel_position(
    id: EntityId,
    position: crate::dock::DockPosition,
    cx: &mut App,
) -> bool {
    let Some(placement) = cx.default_global::<PanelPlacements>().0.get_mut(&id) else {
        return false;
    };
    placement.position = position;
    let key = placement.primary.then(|| placement.key.clone());
    let value = match position {
        crate::dock::DockPosition::Left => "left",
        crate::dock::DockPosition::Bottom => "bottom",
        crate::dock::DockPosition::Right => "right",
    };
    if let Some(key) = key {
        let kvp = KeyValueStore::global(cx);
        cx.background_spawn(async move { kvp.write_kvp(key, value.to_string()).await })
            .detach_and_log_err(cx);
    }
    // Dock's existing settings observer transfers the typed panel and its subscriptions.
    settings::SettingsStore::update_global(cx, |_, _| {});
    true
}

pub struct WorkbenchTokens {
    pub gutter: Pixels,
    pub radius: Pixels,
    pub shell_background: Hsla,
}

impl WorkbenchTokens {
    pub const TITLE_BAR_HEIGHT: Pixels = px(35.);
    pub const TITLE_ICON_SIZE: Pixels = px(16.);
    pub const TITLE_BUTTON_GAP: Pixels = px(4.);
    pub fn label_size(cx: &App) -> Rems {
        ui::WorkbenchStyle::label_size(cx)
    }
    pub const TREE_INDENT: Pixels = px(16.);

    pub fn navigation_width(window: &gpui::Window) -> Pixels {
        px(680.).min((window.viewport_size().width - px(32.)).max(px(1.)))
    }

    pub fn navigation_width_override(window: &gpui::Window, cx: &App) -> Option<Pixels> {
        ActiveWorkbenchUi::is_fleet(cx).then(|| Self::navigation_width(window))
    }

    pub fn fleet(cx: &App) -> Self {
        Self {
            gutter: px(8.),
            radius: px(8.),
            shell_background: cx.theme().colors().title_bar_background,
        }
    }
}

pub fn island_corner_mask(radius: Pixels, background: Hsla) -> impl gpui::IntoElement {
    use gpui::{PathBuilder, Styled, canvas, point};

    // GPUI's content mask is rectangular. Cover only the outside of each arc,
    // so child editors and tab backgrounds cannot paint over the island corners.
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let radius = radius
                .min(bounds.size.width / 2.)
                .min(bounds.size.height / 2.);
            let control = radius * (1. - 0.552_284_8);
            for (origin, horizontal, vertical) in [
                (bounds.origin, 1., 1.),
                (bounds.top_right(), -1., 1.),
                (bounds.bottom_left(), 1., -1.),
                (bounds.bottom_right(), -1., -1.),
            ] {
                let mut path = PathBuilder::fill();
                path.move_to(origin);
                path.line_to(origin + point(radius * horizontal, Pixels::ZERO));
                path.cubic_bezier_to(
                    origin + point(Pixels::ZERO, radius * vertical),
                    origin + point(control * horizontal, Pixels::ZERO),
                    origin + point(Pixels::ZERO, control * vertical),
                );
                path.close();
                if let Some(path) = path.build().log_err() {
                    window.paint_path(path, background);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SavedToolLayout {
    version: u32,
    pub docks: DockStructure,
    #[serde(default)]
    pub regions: Vec<SavedToolRegion>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SavedToolRegion {
    pub position: crate::DockPosition,
    pub extent: f32,
    pub panels: Vec<SavedToolPanel>,
    #[serde(default)]
    pub group_sizes: std::collections::BTreeMap<u32, f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SavedToolPanel {
    pub id: String,
    pub kind: String,
    pub primary: bool,
    pub attached: bool,
    #[serde(default = "tool_pinned_by_default")]
    pub pinned: bool,
    #[serde(default)]
    pub group: u32,
    #[serde(default)]
    pub selected: bool,
}

fn tool_pinned_by_default() -> bool {
    true
}

impl SavedToolLayout {
    pub(crate) fn capture(
        workspace: &crate::Workspace,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> Self {
        Self {
            version: 3,
            docks: workspace.capture_dock_state(window, cx),
            regions: workspace
                .all_docks()
                .iter()
                .map(|dock| dock.read(cx).capture_tool_region(cx))
                .collect(),
        }
    }
}

fn layout_key(id: WorkspaceId, mode: WorkbenchUi) -> String {
    format!("workbench_layout:{}:{}", i64::from(id), mode.key())
}

pub(crate) fn load_tool_layout(id: WorkspaceId, cx: &App) -> Option<SavedToolLayout> {
    let mode = ActiveWorkbenchUi::get(cx).mode;
    let json = KeyValueStore::global(cx)
        .read_kvp(&layout_key(id, mode))
        .log_err()
        .flatten()?;
    decode_tool_layout(&json)
}

fn decode_tool_layout(json: &str) -> Option<SavedToolLayout> {
    let mut layout: SavedToolLayout = serde_json::from_str(json).log_err()?;
    if !matches!(layout.version, 1 | 2 | 3) {
        log::warn!("Unsupported workbench tool layout version; restoring default tools");
        return None;
    }
    let mut positions = Vec::new();
    let mut instance_ids = std::collections::HashSet::new();
    layout.regions.retain_mut(|region| {
        if positions.contains(&region.position) {
            return false;
        }
        positions.push(region.position);
        if !region.extent.is_finite() || region.extent <= 0. {
            region.extent = default_region_extent(region.position).as_f32();
        }
        region.panels.truncate(128);
        region.panels.retain(|panel| {
            !panel.id.is_empty()
                && panel.id.len() <= 128
                && !panel.kind.is_empty()
                && panel.kind.len() <= 128
                && instance_ids.insert(panel.id.clone())
        });
        region.group_sizes.retain(|group, size| {
            size.is_finite()
                && *size > 0.
                && region.panels.iter().any(|panel| panel.group == *group)
        });
        for size in region.group_sizes.values_mut() {
            *size = size.clamp(0.1, 100.);
        }
        true
    });
    Some(layout)
}

pub(crate) fn default_region_extent(position: crate::DockPosition) -> Pixels {
    match position {
        crate::DockPosition::Bottom => px(300.),
        crate::DockPosition::Left | crate::DockPosition::Right => px(360.),
    }
}

pub(crate) async fn save_tool_layout(
    kvp: &KeyValueStore,
    id: WorkspaceId,
    mode: WorkbenchUi,
    layout: SavedToolLayout,
) -> anyhow::Result<()> {
    let json = serde_json::to_string(&layout)?;
    kvp.write_kvp(layout_key(id, mode), json).await
}

pub(crate) fn panel_size_key(workspace: &str, panel: &str, cx: &App) -> String {
    match ActiveWorkbenchUi::get(cx).mode {
        // Preserve existing classic layouts without a destructive migration.
        WorkbenchUi::Classic => format!("{workspace}:{panel}"),
        WorkbenchUi::Fleet => format!("fleet:v1:{workspace}:{panel}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_one_layouts_migrate_without_region_metadata() {
        let original = default_fleet_docks();
        let json = serde_json::json!({ "version": 1, "docks": original }).to_string();
        let decoded = decode_tool_layout(&json).unwrap();
        assert_eq!(decoded.docks, original);
        assert!(decoded.regions.is_empty());
    }

    #[test]
    fn invalid_region_sizes_and_duplicate_instances_are_repaired() {
        use crate::DockPosition;
        let panel = SavedToolPanel {
            id: "files:one".into(),
            kind: "ProjectPanel".into(),
            primary: false,
            attached: true,
            pinned: true,
            group: 0,
            selected: false,
        };
        let json = serde_json::to_string(&SavedToolLayout {
            version: 2,
            docks: default_fleet_docks(),
            regions: vec![
                SavedToolRegion {
                    position: DockPosition::Bottom,
                    extent: -12.,
                    panels: vec![panel.clone(), panel.clone()],
                    group_sizes: Default::default(),
                },
                SavedToolRegion {
                    position: DockPosition::Right,
                    extent: 420.,
                    panels: vec![panel.clone()],
                    group_sizes: Default::default(),
                },
                SavedToolRegion {
                    position: DockPosition::Bottom,
                    extent: 999.,
                    panels: vec![panel],
                    group_sizes: Default::default(),
                },
            ],
        })
        .unwrap();
        let decoded = decode_tool_layout(&json).unwrap();
        assert_eq!(decoded.regions.len(), 2);
        assert_eq!(decoded.regions[0].extent, 300.);
        assert_eq!(decoded.regions[0].panels.len(), 1);
        assert_eq!(decoded.regions[1].extent, 420.);
        assert!(decoded.regions[1].panels.is_empty());
    }

    #[test]
    fn damaged_tools_cannot_break_document_restoration() {
        assert!(decode_tool_layout("invalid").is_none());
        let json = serde_json::to_string(&SavedToolLayout {
            version: 99,
            docks: DockStructure::default(),
            regions: Vec::new(),
        })
        .unwrap();
        assert!(decode_tool_layout(&json).is_none());
        let docks = DockStructure::default();
        let json = serde_json::to_string(&SavedToolLayout {
            version: 1,
            docks: docks.clone(),
            regions: Vec::new(),
        })
        .unwrap();
        assert_eq!(
            decode_tool_layout(&json).map(|layout| layout.docks),
            Some(docks)
        );
    }
}

impl Workspace {
    pub fn can_hide_editor_area(&self, cx: &App) -> bool {
        ActiveWorkbenchUi::is_fleet(cx)
            && self
                .all_docks()
                .iter()
                .any(|dock| dock.read(cx).has_visible_tools(cx))
    }

    pub fn editor_area_visible(&self, cx: &App) -> bool {
        self.visible_maximized_tool_group(cx).is_none()
            && (self.editor_area != EditorArea::Hidden || !self.can_hide_editor_area(cx))
    }

    pub fn is_dock_visible(&self, position: DockPosition, cx: &App) -> bool {
        self.dock_at_position(position).read(cx).is_open()
            && self
                .visible_maximized_tool_group(cx)
                .is_none_or(|(maximized_position, _)| maximized_position == position)
    }

    pub(crate) fn visible_maximized_tool_group(&self, cx: &App) -> Option<(DockPosition, u32)> {
        self.maximized_tool_group.filter(|(position, group)| {
            let dock = self.dock_at_position(*position).read(cx);
            dock.is_open() && dock.selected_tool_index(*group, cx).is_some()
        })
    }

    pub(crate) fn reveal_editor_area(&mut self, cx: &mut Context<Self>) {
        let was_maximized = self.maximized_tool_group.take().is_some();
        if self.editor_area == EditorArea::Hidden || was_maximized {
            self.editor_area = EditorArea::Visible;
            cx.notify();
        }
    }

    pub(crate) fn reconcile_tool_layout(&mut self, cx: &mut Context<Self>) {
        let group = self.visible_maximized_tool_group(cx);
        let restore_editor =
            self.editor_area == EditorArea::Hidden && !self.can_hide_editor_area(cx);
        if self.maximized_tool_group != group || restore_editor {
            self.maximized_tool_group = group;
            if restore_editor {
                self.editor_area = EditorArea::Visible;
            }
            cx.notify();
        }
    }

    pub(crate) fn can_expand_first_tool(&self, cx: &App) -> bool {
        self.editor_area == EditorArea::Automatic
            && self.maximized_tool_group.is_none()
            && self.project.read(cx).visible_worktrees(cx).next().is_none()
            && self.panes.iter().all(|pane| pane.read(cx).items_len() == 0)
    }

    pub(crate) fn expand_first_tool(&mut self, cx: &mut Context<Self>) {
        if self.can_expand_first_tool(cx) && self.can_hide_editor_area(cx) {
            self.editor_area = EditorArea::Hidden;
            cx.notify();
        }
    }

    pub(crate) fn toggle_editor_area(
        &mut self,
        _: &crate::ToggleEditorArea,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !ActiveWorkbenchUi::is_fleet(cx) {
            cx.propagate();
        } else if !self.editor_area_visible(cx) {
            self.focus_center_pane(window, cx);
        } else if self.can_hide_editor_area(cx) {
            self.clear_pane_zoom_for_tools(window, cx);
            self.editor_area = EditorArea::Hidden;
            self.focus_visible_content(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn toggle_tool_group_zoom(
        &mut self,
        position: DockPosition,
        group: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dock = self.dock_at_position(position).clone();
        let Some(index) = dock
            .read(cx)
            .selected_tool_index(group, cx)
            .filter(|_| dock.read(cx).is_open())
        else {
            return;
        };
        let target = (position, group);
        if self.maximized_tool_group == Some(target) {
            self.maximized_tool_group = None;
        } else {
            self.clear_pane_zoom_for_tools(window, cx);
            self.maximized_tool_group = Some(target);
        }
        dock.update(cx, |dock, cx| {
            dock.activate_panel(index, window, cx);
            if let Some(panel) = dock.active_panel()
                && !panel.panel_focus_handle(cx).contains_focused(window, cx)
            {
                panel.activation_focus_handle(cx).focus(window, cx);
            }
        });
        cx.notify();
    }

    fn clear_pane_zoom_for_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.zoomed.take().is_some() {
            self.zoomed_position = None;
            for pane in &self.panes {
                pane.update(cx, |pane, cx| pane.set_zoomed(false, cx));
            }
            for dock in self.all_docks() {
                dock.update(cx, |dock, cx| dock.zoom_out(window, cx));
            }
            cx.emit(crate::Event::ZoomChanged);
        }
    }

    pub(crate) fn focus_visible_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reconcile_tool_layout(cx);
        if !self.editor_area_visible(cx) {
            let maximized = self.visible_maximized_tool_group(cx);
            let mut focus_handles = self
                .all_docks()
                .into_iter()
                .map(|dock| dock.read(cx))
                .filter(|dock| {
                    dock.has_visible_tools(cx)
                        && maximized.is_none_or(|(position, _)| dock.position() == position)
                })
                .map(|dock| dock.focus_handle(cx));
            if let Some(first) = focus_handles.next() {
                if !first.contains_focused(window, cx)
                    && !focus_handles.any(|handle| handle.contains_focused(window, cx))
                {
                    first.focus(window, cx);
                }
                return;
            }
        }
        self.focus_center_pane(window, cx);
    }

    fn render_tool_layout(&self, window: &mut Window, cx: &mut App) -> ui::Div {
        use ui::prelude::*;

        if let Some((position, _)) = self.visible_maximized_tool_group(cx) {
            return v_flex().size_full().children(self.render_dock(
                position,
                self.dock_at_position(position),
                window,
                cx,
            ));
        }

        let gutter = WorkbenchTokens::fleet(cx).gutter;
        let mut side_docks = Vec::new();
        for position in [DockPosition::Left, DockPosition::Right] {
            let dock = self.dock_at_position(position);
            if dock.read(cx).is_open()
                && let Some(mut element) = self.render_dock(position, dock, window, cx)
            {
                element.style().flex_grow = Some(dock.read(cx).fleet_extent().as_f32().max(1.));
                side_docks.push(element);
            }
        }
        let has_sides = !side_docks.is_empty();
        let bottom = self.bottom_dock.read(cx);
        let bottom_extent = bottom.fleet_extent();
        let bottom_dock = if bottom.is_open() {
            self.render_dock(DockPosition::Bottom, &self.bottom_dock, window, cx)
        } else {
            None
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap(gutter)
            .when(has_sides, |this| {
                this.child(
                    h_flex()
                        .items_stretch()
                        .flex_1()
                        .min_h_0()
                        .gap(gutter)
                        .children(side_docks),
                )
            })
            .when_some(bottom_dock, |this, bottom| {
                this.child(bottom.when(has_sides, |bottom| {
                    bottom
                        .flex_none()
                        .h(bottom_extent.min(window.viewport_size().height * 0.55))
                }))
            })
    }

    pub(crate) fn render_workbench_panes(
        &self,
        bottom_dock_layout: crate::BottomDockLayout,
        centered_paddings: (Option<ui::Div>, Option<ui::Div>),
        pane_render_context: &crate::PaneRenderContext,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> ui::Div {
        use crate::BottomDockLayout;
        use ui::prelude::*;
        if !self.editor_area_visible(cx) {
            return self.render_tool_layout(window, cx);
        }
        match bottom_dock_layout {
            BottomDockLayout::Full => div()
                .flex()
                .flex_col()
                .h_full()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .overflow_hidden()
                        .children(self.render_dock(DockPosition::Left, &self.left_dock, window, cx))
                        .child(
                            div().flex().flex_col().flex_1().overflow_hidden().child(
                                h_flex()
                                    .flex_1()
                                    .when_some(centered_paddings.0, |this, p| {
                                        this.child(p.border_r_1())
                                    })
                                    .child(self.render_center(pane_render_context, window, cx))
                                    .when_some(centered_paddings.1, |this, p| {
                                        this.child(p.border_l_1())
                                    }),
                            ),
                        )
                        .children(self.render_dock(
                            DockPosition::Right,
                            &self.right_dock,
                            window,
                            cx,
                        )),
                )
                .child(div().w_full().children(self.render_dock(
                    DockPosition::Bottom,
                    &self.bottom_dock,
                    window,
                    cx,
                ))),

            BottomDockLayout::LeftAligned => div()
                .flex()
                .flex_row()
                .h_full()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .h_full()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_1()
                                .children(self.render_dock(
                                    DockPosition::Left,
                                    &self.left_dock,
                                    window,
                                    cx,
                                ))
                                .child(
                                    div().flex().flex_col().flex_1().overflow_hidden().child(
                                        h_flex()
                                            .flex_1()
                                            .when_some(centered_paddings.0, |this, p| {
                                                this.child(p.border_r_1())
                                            })
                                            .child(self.render_center(
                                                pane_render_context,
                                                window,
                                                cx,
                                            ))
                                            .when_some(centered_paddings.1, |this, p| {
                                                this.child(p.border_l_1())
                                            }),
                                    ),
                                ),
                        )
                        .child(div().w_full().children(self.render_dock(
                            DockPosition::Bottom,
                            &self.bottom_dock,
                            window,
                            cx,
                        ))),
                )
                .children(self.render_dock(DockPosition::Right, &self.right_dock, window, cx)),
            BottomDockLayout::RightAligned => div()
                .flex()
                .flex_row()
                .h_full()
                .children(self.render_dock(DockPosition::Left, &self.left_dock, window, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .h_full()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_1()
                                .child(
                                    div().flex().flex_col().flex_1().overflow_hidden().child(
                                        h_flex()
                                            .flex_1()
                                            .when_some(centered_paddings.0, |this, p| {
                                                this.child(p.border_r_1())
                                            })
                                            .child(self.render_center(
                                                pane_render_context,
                                                window,
                                                cx,
                                            ))
                                            .when_some(centered_paddings.1, |this, p| {
                                                this.child(p.border_l_1())
                                            }),
                                    ),
                                )
                                .children(self.render_dock(
                                    DockPosition::Right,
                                    &self.right_dock,
                                    window,
                                    cx,
                                )),
                        )
                        .child(div().w_full().children(self.render_dock(
                            DockPosition::Bottom,
                            &self.bottom_dock,
                            window,
                            cx,
                        ))),
                ),
            BottomDockLayout::Contained => div()
                .flex()
                .flex_row()
                .h_full()
                .children(self.render_dock(DockPosition::Left, &self.left_dock, window, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .flex_1()
                                .when_some(centered_paddings.0, |this, p| {
                                    this.child(p.border_r_1())
                                })
                                .child(self.render_center(pane_render_context, window, cx))
                                .when_some(centered_paddings.1, |this, p| {
                                    this.child(p.border_l_1())
                                }),
                        )
                        .children(self.render_dock(
                            DockPosition::Bottom,
                            &self.bottom_dock,
                            window,
                            cx,
                        )),
                )
                .children(self.render_dock(DockPosition::Right, &self.right_dock, window, cx)),
        }
    }
}
