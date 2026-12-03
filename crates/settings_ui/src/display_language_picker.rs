use std::sync::Arc;

use fs::Fs;
use gpui::{
    App, Context, DismissEvent, ReadGlobal as _, SharedString, Task, Window, i18n::translate,
};
use picker::{Picker, PickerDelegate};
use settings::{SettingsStore, UiLanguage, update_settings_file_with_completion};
use strum::VariantArray;
use ui::{ListItem, ListItemSpacing, prelude::*};
use workspace::{Workspace, notifications::DetachAndPromptErr as _};

pub(super) fn toggle(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let fs = workspace.app_state().fs.clone();
    workspace.toggle_modal(window, cx, |window, cx| {
        Picker::uniform_list(
            DisplayLanguagePicker {
                fs,
                matches: Vec::new(),
                selected_index: 0,
            },
            window,
            cx,
        )
        .reopenable(false, cx)
    });
}

struct DisplayLanguagePicker {
    fs: Arc<dyn Fs>,
    matches: Vec<UiLanguage>,
    selected_index: usize,
}

fn configured_language(cx: &App) -> UiLanguage {
    SettingsStore::global(cx)
        .merged_settings()
        .ui_language
        .unwrap_or_default()
}

impl PickerDelegate for DisplayLanguagePicker {
    type ListItem = ListItem;

    fn name() -> &'static str {
        "display language picker"
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(&mut self, index: usize, _: &mut Window, _: &mut Context<Picker<Self>>) {
        self.selected_index = index;
    }

    fn placeholder_text(&self, _: &mut Window, cx: &mut App) -> Arc<str> {
        translate(cx, "Select Display Language…").into()
    }

    fn no_matches_text(&self, _: &mut Window, cx: &mut App) -> Option<SharedString> {
        Some(translate(cx, "No matches").into())
    }

    fn update_matches(
        &mut self,
        query: String,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let query = query.trim().to_lowercase();
        self.matches = UiLanguage::VARIANTS
            .iter()
            .copied()
            .filter(|language| {
                let keywords = match language {
                    UiLanguage::System => "follow system 跟随系统",
                    UiLanguage::SimplifiedChinese => "simplified chinese 简体中文 zh-cn",
                    UiLanguage::English => "english 英语 英文",
                };
                keywords.contains(&query)
            })
            .collect();
        let configured = configured_language(cx);
        self.selected_index = self
            .matches
            .iter()
            .position(|language| *language == configured)
            .unwrap_or_default();
        Task::ready(())
    }

    fn confirm(&mut self, _: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(&language) = self.matches.get(self.selected_index) else {
            return;
        };
        let completion =
            update_settings_file_with_completion(self.fs.clone(), cx, move |settings, _| {
                settings.ui_language = Some(language);
            });
        cx.spawn(async move |_, _| completion.await?)
            .detach_and_prompt_err(
                translate(cx, "Could not save the display language"),
                window,
                cx,
                |_, _, _| None,
            );
        self.dismissed(window, cx);
    }

    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        cx.emit(DismissEvent);
    }

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        _: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let language = *self.matches.get(index)?;
        let label = match language {
            UiLanguage::System => translate(cx, "Follow System"),
            UiLanguage::SimplifiedChinese => "简体中文",
            UiLanguage::English => "English",
        };
        Some(
            ListItem::new(index)
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(selected)
                .child(Label::new(label))
                .when(language == configured_language(cx), |item| {
                    item.end_slot(Icon::new(IconName::Check).color(Color::Muted))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Entity, TestAppContext, VisualTestContext, i18n::InterfaceLocale};
    use project::Project;
    use settings::RootUserSettings as _;
    use workspace::{AppState, MultiWorkspace};

    fn open_picker(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
    ) -> Entity<Picker<DisplayLanguagePicker>> {
        cx.dispatch_action(crate::ChangeDisplayLanguage);
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            assert!(
                workspace
                    .items_of_type::<crate::SettingsWindow>(cx)
                    .next()
                    .is_none()
            );
            workspace
                .active_modal::<Picker<DisplayLanguagePicker>>(cx)
                .expect("display language picker should be open")
        })
    }

    #[gpui::test]
    async fn display_language_picker_commits_only_on_confirmation(cx: &mut TestAppContext) {
        let app_state = cx.update(|cx| {
            crate::test::register_settings(cx);
            let app_state = AppState::test(cx);
            AppState::set_global(app_state.clone(), cx);
            crate::init(cx);
            app_state
        });
        let settings_path = paths::settings_file();
        let initial_settings = "{\n  // User preference\n  \"ui_language\": \"en\"\n}";
        app_state
            .fs
            .atomic_write(settings_path.to_path_buf(), initial_settings.into())
            .await
            .unwrap();

        let project = Project::test(app_state.fs.clone(), [], cx).await;
        let (window, cx) =
            cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let workspace = window.read_with(cx, |window, _| window.workspace().clone());
        let picker = open_picker(&workspace, cx);
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.matches, UiLanguage::VARIANTS);
            assert_eq!(
                picker.delegate.matches[picker.delegate.selected_index],
                UiLanguage::English
            );
        });

        cx.simulate_input("中文");
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.matches, [UiLanguage::SimplifiedChinese]);
        });
        cx.dispatch_action(menu::Cancel);
        cx.run_until_parked();
        assert_eq!(
            app_state.fs.load(settings_path).await.unwrap(),
            initial_settings
        );

        let picker = open_picker(&workspace, cx);
        cx.simulate_input("zh-CN");
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.matches, [UiLanguage::SimplifiedChinese]);
        });
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();
        let saved = app_state.fs.load(settings_path).await.unwrap();
        assert!(saved.contains("// User preference"));
        assert_eq!(
            settings::SettingsContent::parse_json_with_comments(&saved)
                .unwrap()
                .ui_language,
            Some(UiLanguage::SimplifiedChinese)
        );
        workspace.read_with(cx, |workspace, cx| {
            assert!(
                workspace
                    .active_modal::<Picker<DisplayLanguagePicker>>(cx)
                    .is_none()
            );
            assert_eq!(
                InterfaceLocale::current(cx),
                InterfaceLocale::SimplifiedChinese
            );
        });

        let picker = open_picker(&workspace, cx);
        picker.read_with(cx, |picker, _| {
            assert_eq!(
                picker.delegate.matches[picker.delegate.selected_index],
                UiLanguage::SimplifiedChinese
            );
        });
    }
}
