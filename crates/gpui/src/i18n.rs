//! Language selection and bundled translations for application-owned interface text.

use crate::{App, Global};

include!(concat!(env!("OUT_DIR"), "/interface_catalog.rs"));

/// Effective language shared by windows in the same application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InterfaceLocale {
    /// English, also used for messages without a translation.
    #[default]
    English,
    /// Simplified Chinese.
    SimplifiedChinese,
}

impl Global for InterfaceLocale {}

impl InterfaceLocale {
    /// Snapshot the preferred language while constructing a menu or a group of labels.
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    /// Translate a message in this language, preserving the original if it has no entry.
    pub fn text(self, english: &str) -> &str {
        match self {
            Self::English => english,
            Self::SimplifiedChinese => chinese_text(english).unwrap_or(english),
        }
    }

    /// Match the first supported system preference, respecting explicit script subtags.
    pub fn from_preferences(preferences: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        for preference in preferences {
            let mut tags = preference.as_ref().split(['-', '_']);
            let Some(language) = tags.next() else {
                continue;
            };
            if language.eq_ignore_ascii_case("en") {
                return Self::English;
            }
            if language.eq_ignore_ascii_case("zh") {
                let mut script = None;
                let mut traditional_region = false;
                for subtag in tags.take_while(|tag| tag.len() > 1) {
                    if subtag.len() == 4 {
                        script = Some(subtag);
                    }
                    traditional_region |= ["TW", "HK", "MO"]
                        .iter()
                        .any(|region| subtag.eq_ignore_ascii_case(region));
                }
                if script.map_or(!traditional_region, |value| {
                    value.eq_ignore_ascii_case("Hans")
                }) {
                    return Self::SimplifiedChinese;
                }
            }
        }
        Self::English
    }
}

/// Look up an English source message regardless of the current interface language.
pub fn chinese_text(english: &str) -> Option<&'static str> {
    let position = CHINESE
        .binary_search_by_key(&english, |&(key, _)| key)
        .ok()?;
    Some(CHINESE[position].1)
}

/// Whether Simplified Chinese is active for this application.
pub fn chinese(cx: &App) -> bool {
    cx.try_global::<InterfaceLocale>() == Some(&InterfaceLocale::SimplifiedChinese)
}

/// Resolve application-owned text. User data and process output should be displayed verbatim.
pub fn translate<'a>(cx: &App, english: &'a str) -> &'a str {
    InterfaceLocale::current(cx).text(english)
}

#[cfg(test)]
mod tests {
    use super::InterfaceLocale::{self, English, SimplifiedChinese};

    #[test]
    fn interface_catalog_preserves_english_and_untranslated_messages() {
        for key in [
            "Display Language",
            "Close Saved",
            "Search tools",
            "Run & Debug",
            "Copy Path",
        ] {
            assert_eq!(English.text(key), key);
            assert_ne!(SimplifiedChinese.text(key), key);
        }
        assert_eq!(
            SimplifiedChinese.text("extension-defined label"),
            "extension-defined label"
        );
    }

    #[test]
    fn respects_os_language_preference_order_and_script() {
        for (preferences, expected) in [
            (vec!["de-DE", "zh-SG", "en-US"], SimplifiedChinese),
            (vec!["en-GB", "zh-CN"], English),
            (vec!["zh-Hans-TW"], SimplifiedChinese),
            (vec!["zh-Hant-CN", "zh-HK", "en-US"], English),
            (vec!["zh_TW", "ZH-hANs"], SimplifiedChinese),
            (vec![], English),
        ] {
            assert_eq!(InterfaceLocale::from_preferences(preferences), expected);
        }
    }
}
