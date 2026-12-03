use gpui::{App, Global, UpdateGlobal};

use crate::{self as settings, RegisterSetting, Settings, SettingsContent, WorkbenchUi};

#[derive(RegisterSetting)]
pub struct WorkbenchUiSettings {
    pub mode: WorkbenchUi,
}

impl Settings for WorkbenchUiSettings {
    fn from_settings(content: &SettingsContent) -> Self {
        Self {
            mode: content.workbench_ui.unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct ActiveWorkbenchUi {
    pub mode: WorkbenchUi,
    pub launch_override: bool,
}

impl Global for ActiveWorkbenchUi {}

impl ActiveWorkbenchUi {
    pub fn init(cx: &mut App) {
        let requested = WorkbenchUiSettings::get_global(cx).mode;
        let launch_override = std::env::var("LINELOFT_UI").ok();
        Self::resolve(requested, launch_override.as_deref()).activate(cx);
    }

    fn activate(self, cx: &mut App) {
        cx.set_global(self);
        if self.mode == WorkbenchUi::Classic {
            // Apply the Classic preset to the defaults before merging user settings.
            crate::SettingsStore::update_global(cx, |store, cx| {
                store.update_default_settings(cx, |settings| {
                    settings.theme.ui_font_family =
                        Some(crate::FontFamilyName(".LineloftSans".into()));
                    settings.theme.buffer_font_family =
                        Some(crate::FontFamilyName(".LineloftMono".into()));
                    settings.theme.buffer_font_size = Some(15.0.into());
                    settings.theme.buffer_line_height = Some(crate::BufferLineHeight::Comfortable);
                    let tabs = settings.tabs.get_or_insert_default();
                    tabs.file_icons = Some(false);
                    tabs.git_status = Some(false);
                    tabs.show_close_button = Some(crate::ShowCloseButton::Hover);
                    settings
                        .status_bar
                        .get_or_insert_default()
                        .line_endings_button = Some(false);
                });
            });
        }
    }

    fn resolve(requested: WorkbenchUi, launch_override: Option<&str>) -> Self {
        let mode = match launch_override {
            None => requested,
            Some("classic") => WorkbenchUi::Classic,
            Some("fleet") => WorkbenchUi::Fleet,
            Some(_) => {
                log::warn!("Invalid LINELOFT_UI override; using the classic workbench");
                WorkbenchUi::Classic
            }
        };
        Self {
            mode,
            launch_override: launch_override.is_some(),
        }
    }

    pub fn get(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    pub fn is_fleet(cx: &App) -> bool {
        Self::get(cx).mode == WorkbenchUi::Fleet
    }

    pub fn restart_pending(cx: &App) -> bool {
        let active = Self::get(cx);
        !active.launch_override && active.mode != WorkbenchUiSettings::get_global(cx).mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ReadGlobal, UpdateGlobal};

    #[gpui::test]
    fn fleet_presets_respect_explicit_preferences(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            crate::SettingsStore::update_global(cx, |store, cx| {
                store.set_user_settings(r#"{"workbench_ui":"fleet","ui_font_family":"Custom UI","buffer_font_family":"Custom Mono","buffer_font_size":17,"buffer_line_height":"standard","tabs":{"file_icons":false},"status_bar":{"line_endings_button":false}}"#, cx).unwrap();
            });
            let preview = crate::SettingsStore::global(cx).merged_settings().preview_tabs.clone();
            ActiveWorkbenchUi::resolve(WorkbenchUi::Fleet, None).activate(cx);
            let content = crate::SettingsStore::global(cx).merged_settings();
            assert_eq!(content.tabs.as_ref().unwrap().file_icons, Some(false));
            assert_eq!(content.tabs.as_ref().unwrap().git_status, Some(true));
            assert_eq!(content.status_bar.as_ref().unwrap().line_endings_button, Some(false));
            assert_eq!(content.preview_tabs, preview);
            assert_eq!(content.theme.ui_font_family.as_ref().unwrap().0.as_ref(), "Custom UI");
            assert_eq!(content.theme.buffer_font_family.as_ref().unwrap().0.as_ref(), "Custom Mono");
            assert_eq!(content.theme.buffer_font_size, Some(17.0.into()));
            assert_eq!(content.theme.buffer_line_height, Some(crate::BufferLineHeight::Standard));
        });
    }

    #[gpui::test]
    fn defaults_match_fleet_and_classic_preserves_overrides(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            let requested = WorkbenchUiSettings::get_global(cx).mode;
            assert_eq!(requested, WorkbenchUi::Fleet);
            let fleet = crate::SettingsStore::global(cx).merged_settings();
            assert_eq!(fleet.theme.buffer_font_size, Some(13.0.into()));
            assert_eq!(
                fleet.theme.buffer_line_height,
                Some(crate::BufferLineHeight::Custom(1.7))
            );
            assert_eq!(
                fleet.tabs.as_ref().unwrap().show_close_button,
                Some(crate::ShowCloseButton::Always)
            );

            crate::SettingsStore::update_global(cx, |store, cx| {
                store
                    .set_user_settings(r#"{"buffer_font_size":19,"tabs":{"file_icons":true}}"#, cx)
                    .unwrap();
            });
            ActiveWorkbenchUi::resolve(requested, Some("classic")).activate(cx);
            let classic = crate::SettingsStore::global(cx).merged_settings();
            assert_eq!(classic.theme.buffer_font_size, Some(19.0.into()));
            assert_eq!(
                classic.theme.buffer_line_height,
                Some(crate::BufferLineHeight::Comfortable)
            );
            assert_eq!(
                classic
                    .theme
                    .buffer_font_family
                    .as_ref()
                    .unwrap()
                    .0
                    .as_ref(),
                ".LineloftMono"
            );
            let tabs = classic.tabs.as_ref().unwrap();
            assert_eq!(tabs.file_icons, Some(true));
            assert_eq!(tabs.git_status, Some(false));
            assert_eq!(tabs.show_close_button, Some(crate::ShowCloseButton::Hover));
        });
    }

    #[test]
    fn launch_override_is_safe_and_does_not_change_the_preference() {
        assert_eq!(
            ActiveWorkbenchUi::resolve(WorkbenchUi::Fleet, None).mode,
            WorkbenchUi::Fleet
        );
        for value in ["classic", "invalid", ""] {
            let active = ActiveWorkbenchUi::resolve(WorkbenchUi::Fleet, Some(value));
            assert_eq!(active.mode, WorkbenchUi::Classic);
            assert!(active.launch_override);
        }
        assert_eq!(
            ActiveWorkbenchUi::resolve(WorkbenchUi::Classic, Some("fleet")).mode,
            WorkbenchUi::Fleet
        );
    }

    #[gpui::test]
    fn preference_changes_wait_for_restart(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            cx.set_global(ActiveWorkbenchUi::default());
            crate::SettingsStore::update_global(cx, |store, cx| {
                store
                    .set_user_settings(r#"{"workbench_ui":"fleet"}"#, cx)
                    .unwrap();
            });
            assert!(ActiveWorkbenchUi::restart_pending(cx));
            assert!(!ActiveWorkbenchUi::is_fleet(cx));
            cx.set_global(ActiveWorkbenchUi::resolve(
                WorkbenchUiSettings::get_global(cx).mode,
                None,
            ));
            assert!(ActiveWorkbenchUi::is_fleet(cx));
            assert!(!ActiveWorkbenchUi::restart_pending(cx));
        });
    }

    #[gpui::test]
    fn project_cannot_override_workbench_or_change_theme_and_keymap(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            crate::SettingsStore::update_global(cx, |store, cx| {
                store
                    .set_user_settings(
                        r#"{"workbench_ui":"fleet","base_keymap":"JetBrains","theme":"One Light"}"#,
                        cx,
                    )
                    .unwrap();
                store
                    .set_local_settings(
                        crate::WorktreeId::from_usize(1),
                        crate::LocalSettingsPath::InWorktree(
                            util::rel_path::RelPath::new_test("root").into(),
                        ),
                        crate::LocalSettingsKind::Settings,
                        Some(r#"{"workbench_ui":"classic"}"#),
                        cx,
                    )
                    .unwrap();
                assert_eq!(
                    store.get::<WorkbenchUiSettings>(None).mode,
                    WorkbenchUi::Fleet
                );
                let user = &store.raw_user_settings().unwrap().content;
                assert_eq!(user.base_keymap, Some(crate::BaseKeymapContent::JetBrains));
                assert_eq!(
                    user.theme.theme,
                    Some(crate::ThemeSelection::Static(crate::ThemeName(
                        "One Light".into()
                    )))
                );
            });
        });
    }
}
