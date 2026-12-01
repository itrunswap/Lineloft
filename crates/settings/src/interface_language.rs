use gpui::{App, i18n::InterfaceLocale};

use crate::{
    self as settings, RegisterSetting, Settings, SettingsContent, SettingsStore, UiLanguage,
};

#[derive(RegisterSetting)]
pub(super) struct InterfaceLanguageSettings(UiLanguage);

impl Settings for InterfaceLanguageSettings {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(content.ui_language.unwrap_or_default())
    }
}

impl InterfaceLanguageSettings {
    pub(super) fn observe(cx: &mut App) {
        let locale = Self::effective(cx);
        cx.set_global(locale);
        cx.observe_global::<SettingsStore>(Self::apply).detach();
        // GPUI activates observers after the current update. Startup can load user settings in that same update.
        cx.defer(Self::apply);
    }

    fn apply(cx: &mut App) {
        let locale = Self::effective(cx);
        if locale != InterfaceLocale::current(cx) {
            cx.set_global(locale);
            cx.refresh_windows();
        }
    }

    fn effective(cx: &App) -> InterfaceLocale {
        match Self::get_global(cx).0 {
            UiLanguage::English => InterfaceLocale::English,
            UiLanguage::SimplifiedChinese => InterfaceLocale::SimplifiedChinese,
            UiLanguage::System => InterfaceLocale::from_preferences(sys_locale::get_locales()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::UpdateGlobal;

    #[gpui::test]
    fn interface_language_follows_user_settings_only(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            assert_eq!(InterfaceLocale::current(cx), InterfaceLocale::English);
            SettingsStore::update_global(cx, |store, cx| {
                store
                    .set_user_settings(r#"{"ui_language":"zh-CN"}"#, cx)
                    .unwrap();
            });
        });
        cx.update(|cx| {
            assert_eq!(gpui::i18n::translate(cx, "Close Saved"), "关闭已保存项");
            SettingsStore::update_global(cx, |store, cx| {
                store
                    .set_local_settings(
                        crate::WorktreeId::from_usize(1),
                        crate::LocalSettingsPath::InWorktree(
                            util::rel_path::RelPath::new_test("project").into(),
                        ),
                        crate::LocalSettingsKind::Settings,
                        Some(r#"{"ui_language":"en"}"#),
                        cx,
                    )
                    .unwrap();
            });
        });
        cx.update(|cx| {
            assert_eq!(
                InterfaceLocale::current(cx),
                InterfaceLocale::SimplifiedChinese
            );
            SettingsStore::update_global(cx, |store, cx| {
                store.set_user_settings("{}", cx).unwrap();
            });
        });
        cx.update(|cx| assert_eq!(InterfaceLocale::current(cx), InterfaceLocale::English));
    }
}
