use anyhow::Context as _;
use collections::HashMap;
use dap::{Capabilities, adapters::DebugAdapterName};
use db::kvp::KeyValueStore;
use gpui::{Axis, Context, Entity, EntityId, Focusable, Subscription, WeakEntity, Window};
use project::Project;
use serde::{Deserialize, Serialize};
use ui::{App, SharedString};
use util::ResultExt;
use workspace::{Member, Pane, PaneAxis, Workspace};

use crate::session::running::{
    self, RunningState, SubView, breakpoint_list::BreakpointList, console::Console,
    loaded_source_list::LoadedSourceList, memory_view::MemoryView, module_list::ModuleList,
    program_console::ProgramConsole, stack_frame_list::StackFrameList, variable_list::VariableList,
};

#[derive(Clone, Hash, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum DebuggerPaneItem {
    Console,
    Evaluate,
    Variables,
    BreakpointList,
    Frames,
    Modules,
    LoadedSources,
    Terminal,
    MemoryView,
}

impl DebuggerPaneItem {
    pub(crate) fn all() -> &'static [DebuggerPaneItem] {
        static VARIANTS: &[DebuggerPaneItem] = &[
            DebuggerPaneItem::Console,
            DebuggerPaneItem::Evaluate,
            DebuggerPaneItem::Variables,
            DebuggerPaneItem::BreakpointList,
            DebuggerPaneItem::Frames,
            DebuggerPaneItem::Modules,
            DebuggerPaneItem::LoadedSources,
            DebuggerPaneItem::MemoryView,
        ];
        VARIANTS
    }

    pub(crate) fn current(self) -> Self {
        match self {
            Self::Terminal => Self::Console,
            other => other,
        }
    }

    pub(crate) fn is_supported(&self, capabilities: &Capabilities) -> bool {
        match self {
            DebuggerPaneItem::Modules => capabilities.supports_modules_request.unwrap_or_default(),
            DebuggerPaneItem::MemoryView => capabilities
                .supports_read_memory_request
                .unwrap_or_default(),
            DebuggerPaneItem::LoadedSources => capabilities
                .supports_loaded_sources_request
                .unwrap_or_default(),
            _ => true,
        }
    }

    pub(crate) fn to_shared_string(self) -> SharedString {
        match self {
            DebuggerPaneItem::Console | DebuggerPaneItem::Terminal => {
                SharedString::new_static("Console")
            }
            DebuggerPaneItem::Evaluate => SharedString::new_static("Evaluate"),
            DebuggerPaneItem::Variables => SharedString::new_static("Variables"),
            DebuggerPaneItem::BreakpointList => SharedString::new_static("Breakpoints"),
            DebuggerPaneItem::Frames => SharedString::new_static("Frames"),
            DebuggerPaneItem::Modules => SharedString::new_static("Modules"),
            DebuggerPaneItem::LoadedSources => SharedString::new_static("Sources"),
            DebuggerPaneItem::MemoryView => SharedString::new_static("Memory View"),
        }
    }
    pub(crate) fn tab_tooltip(self) -> SharedString {
        let tooltip = match self {
            DebuggerPaneItem::Console | DebuggerPaneItem::Terminal => {
                "Program output and input for this debug session"
            }
            DebuggerPaneItem::Evaluate => {
                "Evaluate expressions in the selected thread and stack frame"
            }
            DebuggerPaneItem::Variables => {
                "Shows current values of local and global variables in the current stack frame"
            }
            DebuggerPaneItem::BreakpointList => "Lists all active breakpoints set in the code",
            DebuggerPaneItem::Frames => {
                "Displays the call stack, letting you navigate between function calls"
            }
            DebuggerPaneItem::Modules => "Shows all modules or libraries loaded by the program",
            DebuggerPaneItem::LoadedSources => {
                "Lists all source files currently loaded and used by the debugger"
            }
            DebuggerPaneItem::MemoryView => "Allows inspection of memory contents",
        };
        SharedString::new_static(tooltip)
    }
}

impl From<DebuggerPaneItem> for SharedString {
    fn from(item: DebuggerPaneItem) -> Self {
        item.to_shared_string()
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SerializedLayout {
    #[serde(default)]
    pub(crate) version: u32,
    pub(crate) panes: SerializedPaneLayout,
    pub(crate) dock_axis: Axis,
}

const LAYOUT_VERSION: u32 = 1;

impl SerializedLayout {
    pub(crate) fn migrate(&mut self) {
        if self.version >= LAYOUT_VERSION {
            return;
        }
        let mut migrated_default = false;
        if let SerializedPaneLayout::Group {
            children, flexes, ..
        } = &mut self.panes
            && let [
                SerializedPaneLayout::Pane(left),
                SerializedPaneLayout::Pane(center),
                SerializedPaneLayout::Pane(right),
            ] = children.as_slice()
            && left.children == [DebuggerPaneItem::Frames, DebuggerPaneItem::BreakpointList]
            && center.children == [DebuggerPaneItem::Console, DebuggerPaneItem::Variables]
            && right.children == [DebuggerPaneItem::Terminal]
        {
            // The old default always reserved a third column, even without a terminal.
            // Only that exact tab arrangement is collapsed; custom groups keep their geometry.
            let left = left.clone();
            *children = vec![
                SerializedPaneLayout::Pane(left),
                SerializedPaneLayout::Pane(SerializedPane {
                    children: vec![
                        DebuggerPaneItem::Console,
                        DebuggerPaneItem::Variables,
                        DebuggerPaneItem::Evaluate,
                    ],
                    active_item: Some(DebuggerPaneItem::Console),
                }),
            ];
            *flexes = Some(vec![0.5, 1.5]);
            migrated_default = true;
        }
        if !migrated_default {
            let has_terminal = self.panes.contains(DebuggerPaneItem::Terminal);
            self.panes.migrate_items(!has_terminal);
        }
        self.version = LAYOUT_VERSION;
    }
}

impl SerializedPaneLayout {
    fn contains(&self, item: DebuggerPaneItem) -> bool {
        match self {
            Self::Pane(pane) => pane.children.contains(&item),
            Self::Group { children, .. } => children.iter().any(|child| child.contains(item)),
        }
    }

    fn migrate_items(&mut self, add_program_console: bool) {
        let migrate = |item| match item {
            DebuggerPaneItem::Console => DebuggerPaneItem::Evaluate,
            DebuggerPaneItem::Terminal => DebuggerPaneItem::Console,
            other => other,
        };
        match self {
            Self::Pane(pane) => {
                let had_console = pane.children.contains(&DebuggerPaneItem::Console);
                for item in &mut pane.children {
                    *item = migrate(*item);
                }
                pane.active_item = pane.active_item.map(migrate);
                if had_console && add_program_console {
                    pane.children.insert(0, DebuggerPaneItem::Console);
                    if pane.active_item == Some(DebuggerPaneItem::Evaluate) {
                        pane.active_item = Some(DebuggerPaneItem::Console);
                    }
                }
            }
            Self::Group { children, .. } => {
                for child in children {
                    child.migrate_items(add_program_console);
                }
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) enum SerializedPaneLayout {
    Pane(SerializedPane),
    Group {
        axis: Axis,
        flexes: Option<Vec<f32>>,
        children: Vec<SerializedPaneLayout>,
    },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct SerializedPane {
    pub children: Vec<DebuggerPaneItem>,
    pub active_item: Option<DebuggerPaneItem>,
}

const DEBUGGER_PANEL_PREFIX: &str = "debugger_panel_";

pub(crate) async fn serialize_pane_layout(
    adapter_name: DebugAdapterName,
    pane_group: SerializedLayout,
    kvp: KeyValueStore,
) -> anyhow::Result<()> {
    let serialized_pane_group = serde_json::to_string(&pane_group)
        .context("Serializing pane group with serde_json as a string")?;
    kvp.write_kvp(
        format!("{DEBUGGER_PANEL_PREFIX}-{adapter_name}"),
        serialized_pane_group,
    )
    .await
}

pub(crate) fn build_serialized_layout(
    pane_group: &Member,
    dock_axis: Axis,
    cx: &App,
) -> SerializedLayout {
    SerializedLayout {
        version: LAYOUT_VERSION,
        dock_axis,
        panes: build_serialized_pane_layout(pane_group, cx),
    }
}

pub(crate) fn build_serialized_pane_layout(pane_group: &Member, cx: &App) -> SerializedPaneLayout {
    match pane_group {
        Member::Axis(PaneAxis {
            axis,
            members,
            flexes,
            bounding_boxes: _,
        }) => SerializedPaneLayout::Group {
            axis: *axis,
            children: members
                .iter()
                .map(|member| build_serialized_pane_layout(member, cx))
                .collect::<Vec<_>>(),
            flexes: Some(flexes.lock().clone()),
        },
        Member::Pane(pane_handle) => SerializedPaneLayout::Pane(serialize_pane(pane_handle, cx)),
    }
}

fn serialize_pane(pane: &Entity<Pane>, cx: &App) -> SerializedPane {
    let pane = pane.read(cx);
    let children = pane
        .items()
        .filter_map(|item| {
            item.act_as::<SubView>(cx)
                .map(|view| view.read(cx).view_kind())
        })
        .collect::<Vec<_>>();

    let active_item = pane
        .active_item()
        .and_then(|item| item.act_as::<SubView>(cx))
        .map(|view| view.read(cx).view_kind());

    SerializedPane {
        children,
        active_item,
    }
}

pub(crate) fn get_serialized_layout(
    adapter_name: impl AsRef<str>,
    kvp: &KeyValueStore,
) -> Option<SerializedLayout> {
    let key = format!("{DEBUGGER_PANEL_PREFIX}-{}", adapter_name.as_ref());

    kvp.read_kvp(&key)
        .log_err()
        .flatten()
        .and_then(|value| serde_json::from_str::<SerializedLayout>(&value).ok())
}

pub(crate) fn deserialize_pane_layout(
    serialized: SerializedPaneLayout,
    should_invert: bool,
    workspace: &WeakEntity<Workspace>,
    project: &Entity<Project>,
    stack_frame_list: &Entity<StackFrameList>,
    variable_list: &Entity<VariableList>,
    module_list: &Entity<ModuleList>,
    console: &Entity<Console>,
    breakpoint_list: &Entity<BreakpointList>,
    loaded_sources: &Entity<LoadedSourceList>,
    program_console: &Entity<ProgramConsole>,
    memory_view: &Entity<MemoryView>,
    subscriptions: &mut HashMap<EntityId, Subscription>,
    window: &mut Window,
    cx: &mut Context<RunningState>,
) -> Option<Member> {
    match serialized {
        SerializedPaneLayout::Group {
            axis,
            flexes,
            children,
        } => {
            let mut members = Vec::new();
            for child in children {
                if let Some(new_member) = deserialize_pane_layout(
                    child,
                    should_invert,
                    workspace,
                    project,
                    stack_frame_list,
                    variable_list,
                    module_list,
                    console,
                    breakpoint_list,
                    loaded_sources,
                    program_console,
                    memory_view,
                    subscriptions,
                    window,
                    cx,
                ) {
                    members.push(new_member);
                }
            }

            if members.is_empty() {
                return None;
            }

            if members.len() == 1 {
                return Some(members.remove(0));
            }

            Some(Member::Axis(PaneAxis::load(
                if should_invert { axis.invert() } else { axis },
                members,
                flexes,
            )))
        }
        SerializedPaneLayout::Pane(serialized_pane) => {
            let pane = running::new_debugger_pane(workspace.clone(), project.clone(), window, cx);
            subscriptions.insert(
                pane.entity_id(),
                cx.subscribe_in(&pane, window, RunningState::handle_pane_event),
            );
            let running_state = cx.weak_entity();
            let pane_handle = pane.downgrade();

            let sub_views: Vec<_> = serialized_pane
                .children
                .iter()
                .map(|child| match child {
                    DebuggerPaneItem::Frames => Box::new(SubView::stack_frame_list(
                        stack_frame_list.clone(),
                        running_state.clone(),
                        pane_handle.clone(),
                        cx,
                    )),
                    DebuggerPaneItem::Variables => Box::new(SubView::new(
                        variable_list.focus_handle(cx),
                        variable_list.clone().into(),
                        DebuggerPaneItem::Variables,
                        running_state.clone(),
                        pane_handle.clone(),
                        cx,
                    )),
                    DebuggerPaneItem::BreakpointList => Box::new(SubView::breakpoint_list(
                        breakpoint_list.clone(),
                        running_state.clone(),
                        pane_handle.clone(),
                        cx,
                    )),
                    DebuggerPaneItem::Modules => Box::new(SubView::new(
                        module_list.focus_handle(cx),
                        module_list.clone().into(),
                        DebuggerPaneItem::Modules,
                        running_state.clone(),
                        pane_handle.clone(),
                        cx,
                    )),
                    DebuggerPaneItem::LoadedSources => Box::new(SubView::new(
                        loaded_sources.focus_handle(cx),
                        loaded_sources.clone().into(),
                        DebuggerPaneItem::LoadedSources,
                        running_state.clone(),
                        pane_handle.clone(),
                        cx,
                    )),
                    DebuggerPaneItem::Evaluate => {
                        let view = SubView::console(
                            console.clone(),
                            running_state.clone(),
                            pane_handle.clone(),
                            cx,
                        );
                        Box::new(view)
                    }
                    DebuggerPaneItem::Console | DebuggerPaneItem::Terminal => {
                        Box::new(SubView::new(
                            program_console.focus_handle(cx),
                            program_console.clone().into(),
                            DebuggerPaneItem::Console,
                            running_state.clone(),
                            pane_handle.clone(),
                            cx,
                        ))
                    }
                    DebuggerPaneItem::MemoryView => Box::new(SubView::new(
                        memory_view.focus_handle(cx),
                        memory_view.clone().into(),
                        DebuggerPaneItem::MemoryView,
                        running_state.clone(),
                        pane_handle.clone(),
                        cx,
                    )),
                })
                .collect();

            pane.update(cx, |pane, cx| {
                let mut active_idx = 0;
                for (idx, sub_view) in sub_views.into_iter().enumerate() {
                    if serialized_pane
                        .active_item
                        .is_some_and(|active| active == sub_view.read(cx).view_kind())
                    {
                        active_idx = idx;
                    }
                    pane.add_item(sub_view, false, false, None, window, cx);
                }

                pane.activate_item(active_idx, false, false, window, cx);
            });

            Some(Member::Pane(pane.clone()))
        }
    }
}

#[cfg(test)]
impl SerializedPaneLayout {
    pub(crate) fn in_order(&self) -> Vec<SerializedPaneLayout> {
        let mut panes = vec![];

        Self::inner_in_order(self, &mut panes);
        panes
    }

    fn inner_in_order(&self, panes: &mut Vec<SerializedPaneLayout>) {
        match self {
            SerializedPaneLayout::Pane(_) => panes.push((*self).clone()),
            SerializedPaneLayout::Group {
                axis: _,
                flexes: _,
                children,
            } => {
                for child in children {
                    child.inner_in_order(panes);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn migrates_default_three_columns_once() {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let mut layout: SerializedLayout = serde_json::from_value(json!({
                "dock_axis": axis,
                "panes": { "Group": {
                    "axis": axis.invert(), "flexes": [0.8, 1.1, 1.1],
                    "children": [
                        {"Pane": {"children": ["Frames", "BreakpointList"], "active_item": "BreakpointList"}},
                        {"Pane": {"children": ["Console", "Variables"], "active_item": "Variables"}},
                        {"Pane": {"children": ["Terminal"], "active_item": "Terminal"}}
                    ]
                }}
            })).expect("legacy layout");
            layout.migrate();
            assert_eq!(layout.panes.in_order().len(), 2);
            assert!(layout.panes.contains(DebuggerPaneItem::Console));
            assert!(layout.panes.contains(DebuggerPaneItem::Evaluate));
            assert!(!layout.panes.contains(DebuggerPaneItem::Terminal));
            let saved = serde_json::to_value(&layout).expect("save layout");
            assert_eq!(saved["panes"]["Group"]["flexes"], json!([0.5, 1.5]));
            layout.migrate();
            assert_eq!(
                saved,
                serde_json::to_value(&layout).expect("save migrated layout")
            );
        }
    }

    #[test]
    fn preserves_custom_groups_and_updates_console_meanings() {
        let mut layout: SerializedLayout = serde_json::from_value(json!({
            "dock_axis": Axis::Vertical,
            "panes": { "Group": {
                "axis": Axis::Horizontal, "flexes": [1.2, 0.8],
                "children": [
                    {"Pane": {"children": ["Variables", "Console"], "active_item": "Console"}},
                    {"Pane": {"children": ["Terminal", "Frames"], "active_item": "Terminal"}}
                ]
            }}
        }))
        .expect("custom layout");
        layout.migrate();
        let saved = serde_json::to_value(&layout).expect("save layout");
        assert_eq!(saved["panes"]["Group"]["flexes"], json!([1.2_f32, 0.8_f32]));
        let panes = layout.panes.in_order();
        let [
            SerializedPaneLayout::Pane(left),
            SerializedPaneLayout::Pane(right),
        ] = panes.as_slice()
        else {
            panic!("custom layout must retain both panes");
        };
        assert_eq!(left.active_item, Some(DebuggerPaneItem::Evaluate));
        assert_eq!(right.active_item, Some(DebuggerPaneItem::Console));
        assert_eq!(
            left.children,
            [DebuggerPaneItem::Variables, DebuggerPaneItem::Evaluate]
        );
        assert_eq!(
            right.children,
            [DebuggerPaneItem::Console, DebuggerPaneItem::Frames]
        );
    }

    #[test]
    fn adds_program_output_when_legacy_layout_had_no_terminal() {
        let mut layout: SerializedLayout = serde_json::from_value(json!({
            "dock_axis": Axis::Vertical,
            "panes": { "Pane": {"children": ["Console", "Variables"], "active_item": "Console"}}
        }))
        .expect("legacy single pane");
        layout.migrate();
        let SerializedPaneLayout::Pane(pane) = layout.panes else {
            panic!("single pane")
        };
        assert_eq!(
            pane.children,
            [
                DebuggerPaneItem::Console,
                DebuggerPaneItem::Evaluate,
                DebuggerPaneItem::Variables
            ]
        );
        assert_eq!(pane.active_item, Some(DebuggerPaneItem::Console));
    }
}
