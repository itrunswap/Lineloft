use gpui::{Action, Entity, OwnedMenu, OwnedMenuItem, Subscription, actions};
use project::DisableAiSettings;
use settings::{Settings, SettingsStore};
use workspace::AccessibleMode;

use schemars::JsonSchema;
use serde::Deserialize;

use smallvec::SmallVec;
use ui::{ContextMenu, PopoverMenu, PopoverMenuHandle, Tooltip, prelude::*};

use crate::title_bar_settings::TitleBarSettings;

actions!(
    app_menu,
    [
        /// Activates the menu on the right in the client-side application menu.
        ///
        /// Does not apply to platform menu bars (e.g. on macOS).
        ActivateMenuRight,
        /// Activates the menu on the left in the client-side application menu.
        ///
        /// Does not apply to platform menu bars (e.g. on macOS).
        ActivateMenuLeft
    ]
);

/// Opens the named menu in the client-side application menu.
///
/// Does not apply to platform menu bars (e.g. on macOS).
#[derive(Clone, Deserialize, JsonSchema, PartialEq, Default, Action)]
#[action(namespace = app_menu)]
pub struct OpenApplicationMenu(String);

#[cfg(not(target_os = "macos"))]
pub enum ActivateDirection {
    Left,
    Right,
}

#[derive(Clone)]
struct MenuEntry {
    menu: OwnedMenu,
    handle: PopoverMenuHandle<ContextMenu>,
}

pub struct ApplicationMenu {
    entries: SmallVec<[MenuEntry; 8]>,
    pending_menu_open: Option<String>,
    _settings_subscription: Subscription,
}

impl ApplicationMenu {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let menus = cx.get_menus().unwrap_or_default();

        let entries = Self::build_entries(menus);
        cx.observe_global::<gpui::i18n::InterfaceLocale>(|this, cx| {
            for entry in &this.entries {
                if entry.handle.is_deployed() {
                    entry.handle.hide(cx);
                }
            }
            cx.notify();
        })
        .detach();
        let mut disable_ai = DisableAiSettings::get_global(cx).disable_ai;
        let settings_subscription =
            cx.observe_global::<SettingsStore>(move |application_menu, cx| {
                let new_disable_ai = DisableAiSettings::get_global(cx).disable_ai;
                if new_disable_ai != disable_ai {
                    disable_ai = new_disable_ai;
                    for entry in &application_menu.entries {
                        if entry.handle.is_deployed() {
                            entry.handle.hide(cx);
                        }
                    }
                    let menus = cx.get_menus().unwrap_or_default();
                    application_menu.entries = Self::build_entries(menus);
                }
                cx.notify();
            });

        Self {
            entries,
            pending_menu_open: None,
            _settings_subscription: settings_subscription,
        }
    }

    fn build_entries(menus: Vec<OwnedMenu>) -> SmallVec<[MenuEntry; 8]> {
        menus
            .into_iter()
            .map(|menu| MenuEntry {
                menu,
                handle: PopoverMenuHandle::default(),
            })
            .collect()
    }

    fn sanitize_menu_items(items: Vec<OwnedMenuItem>) -> Vec<OwnedMenuItem> {
        let mut cleaned = Vec::new();
        let mut last_was_separator = false;

        for item in items {
            match item {
                OwnedMenuItem::Separator => {
                    if !last_was_separator {
                        cleaned.push(item);
                        last_was_separator = true;
                    }
                }
                OwnedMenuItem::Submenu(submenu) => {
                    // Skip empty submenus
                    if !submenu.items.is_empty() {
                        cleaned.push(OwnedMenuItem::Submenu(submenu));
                        last_was_separator = false;
                    }
                }
                item => {
                    cleaned.push(item);
                    last_was_separator = false;
                }
            }
        }

        // Remove trailing separator
        if let Some(OwnedMenuItem::Separator) = cleaned.last() {
            cleaned.pop();
        }

        cleaned
    }

    fn title(name: &str, cx: &App) -> SharedString {
        gpui::i18n::translate(cx, name).into()
    }

    fn build_menu_from_items(
        entry: MenuEntry,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<ContextMenu> {
        ContextMenu::build(window, cx, |menu, window, cx| {
            // Grab current focus handle so menu can shown items in context with the focused element
            let menu = menu.when_some(window.focused(cx), |menu, focused| menu.context(focused));
            let sanitized_items = Self::sanitize_menu_items(entry.menu.items);

            sanitized_items
                .into_iter()
                .fold(menu, |menu, item| match item {
                    OwnedMenuItem::Separator => menu.separator(),
                    OwnedMenuItem::Action {
                        name,
                        action,
                        checked,
                        disabled,
                        ..
                    } => menu.action_checked_with_disabled(
                        Self::title(&name, cx),
                        action,
                        checked,
                        disabled,
                    ),
                    OwnedMenuItem::Submenu(submenu) => {
                        submenu
                            .items
                            .into_iter()
                            .fold(menu, |menu, item| match item {
                                OwnedMenuItem::Separator => menu.separator(),
                                OwnedMenuItem::Action {
                                    name,
                                    action,
                                    checked,
                                    disabled,
                                    ..
                                } => menu.action_checked_with_disabled(
                                    Self::title(&name, cx),
                                    action,
                                    checked,
                                    disabled,
                                ),
                                OwnedMenuItem::Submenu(_) => menu,
                                OwnedMenuItem::SystemMenu(_) => {
                                    // A system menu doesn't make sense in this context, so ignore it
                                    menu
                                }
                            })
                    }
                    OwnedMenuItem::SystemMenu(_) => {
                        // A system menu doesn't make sense in this context, so ignore it
                        menu
                    }
                })
        })
    }

    fn render_application_menu(&self, entry: &MenuEntry, cx: &App) -> impl IntoElement {
        let handle = entry.handle.clone();

        let menu_name = entry.menu.name.clone();
        let entry = entry.clone();

        // Application menu must have same ids as first menu item in standard menu
        div()
            .id(format!("{}-menu-item", menu_name))
            .occlude()
            .child(
                PopoverMenu::new(format!("{}-menu-popover", menu_name))
                    .menu(move |window, cx| {
                        Self::build_menu_from_items(entry.clone(), window, cx).into()
                    })
                    .trigger_with_tooltip(
                        IconButton::new(
                            SharedString::from(format!("{}-menu-trigger", menu_name)),
                            ui::IconName::Menu,
                        )
                        .style(ButtonStyle::Subtle)
                        .icon_size(IconSize::Small)
                        .tab_index(0isize)
                        .aria_label(Self::title("Application menu", cx)),
                        Tooltip::text(Self::title("Open Application Menu", cx)),
                    )
                    .with_handle(handle),
            )
    }

    fn append_nested_items(menu: ContextMenu, items: Vec<OwnedMenuItem>, cx: &App) -> ContextMenu {
        Self::sanitize_menu_items(items)
            .into_iter()
            .fold(menu, |menu, item| match item {
                OwnedMenuItem::Separator => menu.separator(),
                OwnedMenuItem::Action {
                    name,
                    action,
                    checked,
                    disabled,
                    ..
                } => menu.action_checked_with_disabled(
                    Self::title(&name, cx),
                    action,
                    checked,
                    disabled,
                ),
                OwnedMenuItem::Submenu(submenu) => {
                    if submenu.disabled {
                        menu.label(Self::title(&submenu.name, cx))
                    } else {
                        menu.submenu(Self::title(&submenu.name, cx), move |menu, _, cx| {
                            Self::append_nested_items(menu, submenu.items.clone(), cx)
                        })
                    }
                }
                OwnedMenuItem::SystemMenu(_) => menu,
            })
    }

    fn fleet_menus(&self) -> Vec<OwnedMenu> {
        let mut menus: Vec<_> = self
            .entries
            .iter()
            .map(|entry| entry.menu.clone())
            .collect();
        if let Some(index) = menus
            .iter()
            .position(|menu| menu.name == product_config::APP_NAME)
        {
            let application = menus.remove(index);
            for item in application.items {
                let destination = match &item {
                    OwnedMenuItem::Submenu(menu) if menu.name == "Settings" => "File",
                    OwnedMenuItem::Action { name, .. } if name.starts_with("Quit ") => "File",
                    OwnedMenuItem::Separator | OwnedMenuItem::SystemMenu(_) => continue,
                    _ => "Help",
                };
                if let Some(menu) = menus.iter_mut().find(|menu| menu.name == destination) {
                    if matches!(&item, OwnedMenuItem::Submenu(_)) {
                        menu.items.insert(0, OwnedMenuItem::Separator);
                        menu.items.insert(0, item);
                    } else {
                        menu.items.push(OwnedMenuItem::Separator);
                        menu.items.push(item);
                    }
                }
            }
        }
        for menu in &mut menus {
            if menu.name == "Selection" {
                menu.name = "Code".into();
            }
            if menu.name == "Go" {
                menu.name = "Goto".into();
            }
        }
        menus.push(OwnedMenu {
            name: "Git".into(),
            disabled: false,
            items: vec![OwnedMenuItem::Action {
                name: "Open Git Panel".into(),
                action: Box::new(lineloft_actions::git_panel::ToggleFocus),
                os_action: None,
                checked: false,
                disabled: false,
            }],
        });
        if let Some(git_menu) = menus.last_mut() {
            for (name, action) in [
                (
                    "Branches",
                    Box::new(lineloft_actions::git::Branch) as Box<dyn Action>,
                ),
                (
                    "Uncommitted Changes",
                    Box::new(lineloft_actions::git::ViewUncommittedChanges),
                ),
                (
                    "Staged Changes",
                    Box::new(lineloft_actions::git::ViewStagedChanges),
                ),
                (
                    "Unstaged Changes",
                    Box::new(lineloft_actions::git::ViewUnstagedChanges),
                ),
                ("Stashes", Box::new(lineloft_actions::git::ViewStash)),
            ] {
                git_menu.items.push(OwnedMenuItem::Action {
                    name: name.into(),
                    action,
                    os_action: None,
                    checked: false,
                    disabled: false,
                });
            }
        }
        let order = [
            "File", "Edit", "View", "Goto", "Code", "Run", "Git", "Window", "Help",
        ];
        menus.sort_by_key(|menu| {
            order
                .iter()
                .position(|name| menu.name == *name)
                .unwrap_or(order.len())
        });
        menus
    }

    fn render_fleet_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let menus = self.fleet_menus();
        let Some(entry) = self.entries.first() else {
            return div().into_any_element();
        };
        let handle = entry.handle.clone();
        if self.pending_menu_open.take().is_some() {
            let handle = handle.clone();
            window.on_next_frame(move |window, cx| handle.show(window, cx));
        }
        div()
            .key_context("ApplicationMenu")
            .child(
                PopoverMenu::new("fleet-application-menu")
                    .menu(move |window, cx| {
                        Some(ContextMenu::build(window, cx, |mut menu, window, cx| {
                            menu = menu.when_some(window.focused(cx), |menu, focused| {
                                menu.context(focused)
                            });
                            for entry in &menus {
                                let items = entry.items.clone();
                                menu = menu.submenu(
                                    Self::title(&entry.name, cx),
                                    move |menu, _, cx| {
                                        Self::append_nested_items(menu, items.clone(), cx)
                                    },
                                );
                            }
                            menu
                        }))
                    })
                    .trigger(
                        crate::workbench_icon_button(
                            "fleet-main-menu",
                            IconName::WorkbenchMenu,
                            window,
                            cx,
                        )
                        .aria_label(Self::title("Application menu", cx))
                        .tooltip(Tooltip::text(Self::title("Main Menu", cx))),
                    )
                    .with_handle(handle),
            )
            .into_any_element()
    }

    fn render_standard_menu(&self, entry: &MenuEntry, cx: &App) -> impl IntoElement {
        let current_handle = entry.handle.clone();

        let menu_name = entry.menu.name.clone();
        let entry = entry.clone();

        let all_handles: Vec<_> = self
            .entries
            .iter()
            .map(|entry| entry.handle.clone())
            .collect();

        div()
            .id(format!("{}-menu-item", menu_name))
            .occlude()
            .child(
                PopoverMenu::new(format!("{}-menu-popover", menu_name))
                    .menu(move |window, cx| {
                        Self::build_menu_from_items(entry.clone(), window, cx).into()
                    })
                    .trigger(
                        Button::new(
                            SharedString::from(format!("{}-menu-trigger", menu_name)),
                            Self::title(&menu_name, cx),
                        )
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .tab_index(0isize),
                    )
                    .with_handle(current_handle.clone()),
            )
            .on_hover(move |hover_enter, window, cx| {
                if *hover_enter
                    && !current_handle.is_deployed()
                    && (open_menus_on_hover(cx)
                        || all_handles.iter().any(|handle| handle.is_deployed()))
                {
                    all_handles.iter().for_each(|h| h.hide(cx));

                    // We need to defer this so that this menu handle can take focus from the previous menu
                    let handle = current_handle.clone();
                    window.defer(cx, move |window, cx| handle.show(window, cx));
                }
            })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn open_menu(
        &mut self,
        action: &OpenApplicationMenu,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.pending_menu_open = Some(action.0.clone());
    }

    #[cfg(not(target_os = "macos"))]
    pub fn navigate_menus_in_direction(
        &mut self,
        direction: ActivateDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            cx.propagate();
            return;
        }
        let current_index = self
            .entries
            .iter()
            .position(|entry| entry.handle.is_deployed());
        let Some(current_index) = current_index else {
            // No menu is open, so there is nothing to switch between. Let the
            // arrow key continue to the title bar's toolbar navigation so it
            // can move focus between title bar controls. Without this, the
            // `left`/`right` bindings in the `ApplicationMenu` context would
            // silently swallow the key as a no-op.
            cx.propagate();
            return;
        };

        let next_index = match direction {
            ActivateDirection::Left => {
                if current_index == 0 {
                    self.entries.len() - 1
                } else {
                    current_index - 1
                }
            }
            ActivateDirection::Right => {
                if current_index == self.entries.len() - 1 {
                    0
                } else {
                    current_index + 1
                }
            }
        };

        self.entries[current_index].handle.hide(cx);

        // We need to defer this so that this menu handle can take focus from the previous menu
        let next_handle = self.entries[next_index].handle.clone();
        cx.defer_in(window, move |_, window, cx| next_handle.show(window, cx));
    }

    pub fn all_menus_shown(&self, cx: &mut Context<Self>) -> bool {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            return false;
        }
        show_menus(cx)
            || self.entries.iter().any(|entry| entry.handle.is_deployed())
            || self.pending_menu_open.is_some()
            // In accessible mode, keep the full menu bar expanded so every menu
            // is individually reachable and labeled for assistive technology.
            || cx.accessible_mode()
    }
}

pub(crate) fn show_menus(cx: &mut App) -> bool {
    !settings::ActiveWorkbenchUi::is_fleet(cx)
        && TitleBarSettings::get_global(cx).show_menus
        && (cfg!(not(target_os = "macos"))
            || option_env!("LINELOFT_USE_CROSS_PLATFORM_MENU").is_some())
}

pub(crate) fn open_menus_on_hover(cx: &mut App) -> bool {
    TitleBarSettings::get_global(cx).open_menus_on_hover
}

impl Render for ApplicationMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            return self.render_fleet_menu(window, cx);
        }
        let all_menus_shown = self.all_menus_shown(cx);

        if let Some(pending_menu_open) = self.pending_menu_open.take()
            && let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.menu.name == pending_menu_open && !entry.handle.is_deployed())
        {
            let handle_to_show = entry.handle.clone();
            let handles_to_hide: Vec<_> = self
                .entries
                .iter()
                .filter(|e| e.menu.name != pending_menu_open && e.handle.is_deployed())
                .map(|e| e.handle.clone())
                .collect();

            if handles_to_hide.is_empty() {
                // We need to wait for the next frame to show all menus first,
                // before we can handle show/hide operations
                window.on_next_frame(move |window, cx| {
                    handles_to_hide.iter().for_each(|handle| handle.hide(cx));
                    window.defer(cx, move |window, cx| handle_to_show.show(window, cx));
                });
            } else {
                // Since menus are already shown, we can directly handle show/hide operations
                handles_to_hide.iter().for_each(|handle| handle.hide(cx));
                cx.defer_in(window, move |_, window, cx| handle_to_show.show(window, cx));
            }
        }

        div()
            .key_context("ApplicationMenu")
            .flex()
            .flex_row()
            .gap_x_1()
            .when(!all_menus_shown && !self.entries.is_empty(), |this| {
                this.child(self.render_application_menu(&self.entries[0], cx))
            })
            .when(all_menus_shown, |this| {
                this.children(
                    self.entries
                        .iter()
                        .map(|entry| self.render_standard_menu(entry, cx)),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Action, Menu, MenuItem, OwnedMenu, OwnedMenuItem, TestAppContext, UpdateGlobal};
    use project::DisableAiSettings;
    use settings::{Settings, SettingsStore};

    use crate::application_menu::{ApplicationMenu, MenuEntry, OpenApplicationMenu};

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            DisableAiSettings::register(cx);
            DisableAiSettings::override_global(DisableAiSettings { disable_ai: false }, cx);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    fn owned_menu(name: &str, item_name: &str) -> OwnedMenu {
        OwnedMenu {
            name: name.into(),
            disabled: false,
            items: vec![OwnedMenuItem::Action {
                name: item_name.to_string(),
                action: OpenApplicationMenu(String::new()).boxed_clone(),
                os_action: None,
                checked: false,
                disabled: false,
            }],
        }
    }

    #[gpui::test]
    fn fleet_menu_preserves_nested_settings_and_all_application_actions(cx: &mut TestAppContext) {
        init_test(cx);
        let (application_menu, cx) = cx.add_window_view(ApplicationMenu::new);
        application_menu.update(cx, |menu, cx| {
            cx.set_global(gpui::i18n::InterfaceLocale::SimplifiedChinese);
            let mut application = owned_menu(product_config::APP_NAME, "About Lineloft");
            application.items.push(OwnedMenuItem::Submenu(owned_menu("Settings", "Open Settings")));
            application.items.push(owned_menu("application", "Quit Lineloft").items.remove(0));
            menu.entries = ApplicationMenu::build_entries(
                std::iter::once(application).chain(["File", "Edit", "Selection", "View", "Go", "Run", "Window", "Help"].map(|name| owned_menu(name, "Original action"))).collect()
            );
            let fleet = menu.fleet_menus();
            assert_eq!(ApplicationMenu::title(&fleet[0].name, cx), "文件");
            assert_eq!(ApplicationMenu::title(&fleet[7].name, cx), "窗口");
            assert_eq!(fleet.iter().map(|menu| menu.name.as_ref()).collect::<Vec<_>>(), ["File", "Edit", "View", "Goto", "Code", "Run", "Git", "Window", "Help"]);
            assert!(matches!(&fleet[0].items[0], OwnedMenuItem::Submenu(settings) if settings.name == "Settings" && settings.items.len() == 1));
            assert!(fleet[0].items.iter().any(|item| matches!(item, OwnedMenuItem::Action { name, .. } if name == "Quit Lineloft")));
            assert!(fleet[8].items.iter().any(|item| matches!(item, OwnedMenuItem::Action { name, .. } if name == "About Lineloft")));
            assert_eq!(menu.entries[0].menu.name, product_config::APP_NAME, "Classic and the native menu retain their original structure");
        });
    }

    fn has_item(entries: &[MenuEntry], menu_name: &str, item_name: &str) -> bool {
        entries.iter().any(|entry| {
            entry.menu.name == menu_name
                && entry.menu.items.iter().any(
                    |item| matches!(item, OwnedMenuItem::Action { name, .. } if name == item_name),
                )
        })
    }

    fn menu_entry<'a>(entries: &'a [MenuEntry], menu_name: &str) -> &'a MenuEntry {
        entries
            .iter()
            .find(|entry| entry.menu.name == menu_name)
            .expect("expected menu")
    }

    fn view_menu(include_agent_panel: bool) -> Menu {
        let mut items = Vec::new();
        if include_agent_panel {
            items.push(MenuItem::action(
                "Agent Panel",
                OpenApplicationMenu(String::new()),
            ));
        }
        items.push(MenuItem::action(
            "Diagnostics",
            OpenApplicationMenu(String::new()),
        ));

        Menu {
            name: "View".into(),
            items,
            disabled: false,
        }
    }

    #[test]
    fn test_build_entries_reflects_current_menu_data() {
        let with_agent_panel =
            ApplicationMenu::build_entries(vec![owned_menu("View", "Agent Panel")]);
        assert!(has_item(&with_agent_panel, "View", "Agent Panel"));

        let without_agent_panel =
            ApplicationMenu::build_entries(vec![owned_menu("View", "Diagnostics")]);
        assert!(!has_item(&without_agent_panel, "View", "Agent Panel"));
    }

    #[gpui::test]
    fn test_entries_refresh_on_settings_change(cx: &mut TestAppContext) {
        init_test(cx);

        cx.update(|cx| {
            cx.set_menus(vec![view_menu(true)]);
        });

        let (app_menu, cx) = cx.add_window_view(|window, cx| ApplicationMenu::new(window, cx));
        let view_handle = cx.update(|window, cx| {
            let view_handle = app_menu.read_with(cx, |app_menu, _| {
                menu_entry(&app_menu.entries, "View").handle.clone()
            });
            view_handle.show(window, cx);
            view_handle
        });
        assert!(view_handle.is_deployed());

        assert!(app_menu.read_with(cx, |app_menu, _| has_item(
            &app_menu.entries,
            "View",
            "Agent Panel"
        )));

        assert!(app_menu.read_with(cx, |app_menu, _| has_item(
            &app_menu.entries,
            "View",
            "Diagnostics"
        )));

        cx.update(|_, cx| {
            cx.set_menus(vec![view_menu(false)]);
            DisableAiSettings::override_global(DisableAiSettings { disable_ai: true }, cx);
        });

        assert!(!view_handle.is_deployed());
        assert!(
            !app_menu.read_with(cx, |app_menu, _| has_item(
                &app_menu.entries,
                "View",
                "Agent Panel"
            )),
            "expected Agent Panel is not in the View menu"
        );

        assert!(app_menu.read_with(cx, |app_menu, _| has_item(
            &app_menu.entries,
            "View",
            "Diagnostics"
        )));

        cx.update(|_, cx| {
            cx.set_menus(vec![view_menu(true)]);
            DisableAiSettings::override_global(DisableAiSettings { disable_ai: false }, cx);
        });

        assert!(app_menu.read_with(cx, |app_menu, _| has_item(
            &app_menu.entries,
            "View",
            "Agent Panel"
        )));
        assert!(app_menu.read_with(cx, |app_menu, _| has_item(
            &app_menu.entries,
            "View",
            "Diagnostics"
        )));
    }

    #[gpui::test]
    fn test_entries_preserve_deployed_menu_on_unrelated_settings_change(cx: &mut TestAppContext) {
        init_test(cx);

        cx.update(|cx| {
            cx.set_menus(vec![
                Menu::new("Lineloft").items([MenuItem::action(
                    "Settings",
                    OpenApplicationMenu(String::new()),
                )]),
                view_menu(true),
            ]);
        });

        let (app_menu, cx) = cx.add_window_view(|window, cx| ApplicationMenu::new(window, cx));

        let lineloft_handle = cx.update(|window, cx| {
            let lineloft_handle = app_menu.read_with(cx, |app_menu, _| {
                menu_entry(&app_menu.entries, "Lineloft").handle.clone()
            });
            lineloft_handle.show(window, cx);
            lineloft_handle
        });
        cx.run_until_parked();
        assert!(lineloft_handle.is_deployed());

        cx.update(|window, cx| {
            let view_handle = app_menu.read_with(cx, |app_menu, _| {
                menu_entry(&app_menu.entries, "View").handle.clone()
            });
            lineloft_handle.hide(cx);
            view_handle.show(window, cx);
        });
        cx.run_until_parked();
        assert!(!lineloft_handle.is_deployed());

        assert!(app_menu.read_with(cx, |app_menu, _| {
            menu_entry(&app_menu.entries, "View").handle.is_deployed()
        }));

        cx.update(|_, cx| {
            SettingsStore::update_global(cx, |_, _| {});
        });
        cx.run_until_parked();

        assert!(app_menu.read_with(cx, |app_menu, _| {
            menu_entry(&app_menu.entries, "View").handle.is_deployed()
        }));
    }
}
