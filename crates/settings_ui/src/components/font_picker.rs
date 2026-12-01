use std::ops::Range;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Role,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, actions, uniform_list,
};
use theme::FontFamilyCache;
use ui::{ListItem, ScrollAxes, Scrollbars, WithScrollbar, WorkbenchStyle, prelude::*};

actions!(
    font_picker,
    [
        /// Moves the font selection up one visible page.
        PreviousPage,
        /// Moves the font selection down one visible page.
        NextPage,
    ]
);

pub struct FontPicker {
    fonts: Vec<SharedString>,
    current_font: SharedString,
    loading: bool,
    missing_font: bool,
    prefix: String,
    last_typed: Option<Instant>,
    selected_index: usize,
    focus_handle: FocusHandle,
    scroll_handle: UniformListScrollHandle,
    on_font_changed: Box<dyn Fn(SharedString, &mut Window, &mut App)>,
}

impl Focusable for FontPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for FontPicker {}

impl FontPicker {
    fn set_fonts(&mut self, mut fonts: Vec<SharedString>) {
        if self.current_font == ".SystemUIFont" && !fonts.contains(&self.current_font) {
            fonts.push(self.current_font.clone());
        }
        fonts.sort_by_cached_key(|font| font.to_lowercase());
        fonts.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let selected = fonts
            .iter()
            .position(|font| font.eq_ignore_ascii_case(&self.current_font));
        self.missing_font = !self.current_font.is_empty() && selected.is_none();
        self.fonts = fonts;
        self.selected_index = selected.unwrap_or(0);
        self.loading = false;
        if !self.fonts.is_empty() {
            self.scroll_handle
                .scroll_to_item(self.selected_index, ScrollStrategy::Center);
        }
    }

    fn visible_rows(&self, window: &Window, cx: &App) -> usize {
        let row_height = WorkbenchStyle::picker_row_height(cx);
        let available_rows = (window.viewport_size().height * 0.5 / row_height).floor() as usize;
        self.fonts.len().min(available_rows.clamp(1, 8))
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.control
            || key.modifiers.platform
            || key.modifiers.alt
            || key.modifiers.function
            || self.fonts.is_empty()
        {
            return;
        }
        let character = key.key_char.as_deref().unwrap_or(&key.key);
        if character.chars().count() != 1 || character.chars().any(char::is_control) {
            return;
        }
        let now = Instant::now();
        if self
            .last_typed
            .is_none_or(|previous| now.duration_since(previous) > Duration::from_millis(900))
        {
            self.prefix.clear();
        }
        self.last_typed = Some(now);
        let typed = character.to_lowercase();
        let cycle = self.prefix == typed;
        if !cycle {
            self.prefix.push_str(&typed);
        }
        let start = self.selected_index + usize::from(cycle);
        let Some(index) = (0..self.fonts.len())
            .map(|offset| (start + offset) % self.fonts.len())
            .find(|index| self.fonts[*index].to_lowercase().starts_with(&self.prefix))
        else {
            return;
        };
        self.select(index, cx);
        cx.stop_propagation();
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected_index = index.min(self.fonts.len().saturating_sub(1));
        self.scroll_handle
            .scroll_to_item(self.selected_index, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(font) = self.fonts.get(self.selected_index) {
            (self.on_font_changed)(font.clone(), window, cx);
        }
        cx.emit(DismissEvent);
    }
}

impl Render for FontPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible_rows = self.visible_rows(window, cx);
        v_flex()
            .id("font-menu")
            .role(Role::Menu)
            .aria_label("Font Family")
            .w(px(320.))
            .py(px(4.))
            .elevation_2(cx)
            .rounded(px(6.))
            .occlude()
            .track_focus(&self.focus_handle)
            .key_context("menu FontPicker")
            .on_action(cx.listener(Self::confirm))
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|this, _: &PreviousPage, window, cx| {
                let page = this.visible_rows(window, cx);
                this.select(this.selected_index.saturating_sub(page), cx);
            }))
            .on_action(cx.listener(|this, _: &NextPage, window, cx| {
                let page = this.visible_rows(window, cx);
                this.select(this.selected_index.saturating_add(page), cx);
            }))
            .on_action(cx.listener(|this, _: &menu::SelectFirst, _, cx| this.select(0, cx)))
            .on_action(cx.listener(|this, _: &menu::SelectLast, _, cx| {
                this.select(this.fonts.len().saturating_sub(1), cx);
            }))
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| {
                let next = if this.selected_index + 1 < this.fonts.len() {
                    this.selected_index + 1
                } else {
                    0
                };
                this.select(next, cx);
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                let previous = this
                    .selected_index
                    .checked_sub(1)
                    .unwrap_or_else(|| this.fonts.len().saturating_sub(1));
                this.select(previous, cx);
            }))
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .when(
                self.loading || self.missing_font || self.fonts.is_empty(),
                |menu| {
                    let status = if self.loading {
                        gpui::i18n::translate(cx, "Loading fonts…").into()
                    } else if self.missing_font {
                        if gpui::i18n::chinese(cx) {
                            format!("无法使用 {}，已使用备用字体。", self.current_font)
                        } else {
                            format!(
                                "{} is unavailable. Using a fallback font.",
                                self.current_font
                            )
                        }
                    } else {
                        gpui::i18n::translate(cx, "No fonts found").into()
                    };
                    menu.child(
                        div().px_2().child(
                            Label::new(status)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                },
            )
            .child(
                div()
                    .id("font-menu-list")
                    .debug_selector(|| "font-menu-list".into())
                    .overflow_hidden()
                    .child(
                        uniform_list(
                            "fonts",
                            self.fonts.len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                range
                                    .filter_map(|index| {
                                        let font = this.fonts.get(index)?.clone();
                                        Some(
                                            ListItem::new(index)
                                                .inset(true)
                                                .height(WorkbenchStyle::picker_row_height(cx))
                                                .selection_background(
                                                    cx.theme().colors().element_hover,
                                                )
                                                .aria_role(Role::MenuItem)
                                                .aria_label(font.clone())
                                                .toggle_state(index == this.selected_index)
                                                .when(index == this.selected_index, |item| {
                                                    item.aria_active_descendant()
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.selected_index = index;
                                                        this.confirm(&menu::Confirm, window, cx);
                                                    },
                                                ))
                                                .child(Label::new(font).truncate()),
                                        )
                                    })
                                    .collect()
                            }),
                        )
                        .h(WorkbenchStyle::picker_row_height(cx) * visible_rows as f32)
                        .track_scroll(&self.scroll_handle),
                    )
                    .custom_scrollbars(
                        Scrollbars::new(ScrollAxes::Vertical)
                            .tracked_scroll_handle(&self.scroll_handle),
                        window,
                        cx,
                    ),
            )
    }
}

pub fn font_picker(
    current_font: SharedString,
    on_font_changed: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut Context<FontPicker>,
) -> FontPicker {
    let current_font: SharedString = gpui::font_name_with_fallbacks(&current_font, &current_font)
        .to_owned()
        .into();
    let focus_handle = cx.focus_handle();
    cx.on_blur(&focus_handle, window, |_, _, cx| cx.emit(DismissEvent))
        .detach();

    let mut picker = FontPicker {
        fonts: Vec::new(),
        current_font,
        loading: true,
        missing_font: false,
        prefix: String::new(),
        last_typed: None,
        selected_index: 0,
        focus_handle,
        scroll_handle: UniformListScrollHandle::new(),
        on_font_changed: Box::new(on_font_changed),
    };
    let cache = FontFamilyCache::global(cx);
    if let Some(fonts) = cache.try_list_font_families() {
        picker.set_fonts(fonts);
    } else {
        cx.spawn(async move |picker, cx| {
            cache.prefetch(cx).await;
            if let Some(fonts) = cache.try_list_font_families() {
                picker
                    .update(cx, |picker, cx| {
                        picker.set_fonts(fonts);
                        cx.notify();
                    })
                    .ok();
            }
        })
        .detach();
    }
    picker
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::UpdateGlobal;

    #[gpui::test]
    fn workbench_font_picker_navigation_and_scaled_rows(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            settings::init(cx);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            menu::init();
            cx.bind_keys(
                settings::KeymapFile::load_asset_allow_partial_failure(
                    settings::DEFAULT_KEYMAP_PATH,
                    cx,
                )
                .expect("platform keymap"),
            );
            cx.set_global(settings::ActiveWorkbenchUi {
                mode: settings::WorkbenchUi::Fleet,
                launch_override: false,
            });
            FontFamilyCache::global(cx).list_font_families(cx);
        });
        let (picker, cx) = cx.add_window_view(|window, cx| {
            let mut picker = font_picker("Missing".into(), |_, _, _| {}, window, cx);
            picker.set_fonts(
                [
                    "Alpha", "Beta", "Delta", "Echo", "Foxtrot", "Gamma", "Jet", "Juniper",
                    "Omega", "Zeta",
                ]
                .into_iter()
                .map(Into::into)
                .collect(),
            );
            window.focus(&picker.focus_handle, cx);
            picker
        });
        assert!(picker.read_with(cx, |picker, _| picker.missing_font));
        cx.simulate_keystrokes("j");
        assert_eq!(
            picker.read_with(cx, |p, _| p.fonts[p.selected_index].clone()),
            "Jet"
        );
        cx.simulate_keystrokes("j u");
        assert_eq!(
            picker.read_with(cx, |p, _| p.fonts[p.selected_index].clone()),
            "Juniper"
        );
        cx.simulate_keystrokes("pageup");
        assert_eq!(picker.read_with(cx, |p, _| p.selected_index), 0);
        cx.simulate_keystrokes("end");
        assert_eq!(picker.read_with(cx, |p, _| p.selected_index), 9);
        cx.simulate_keystrokes("home");
        assert_eq!(picker.read_with(cx, |p, _| p.selected_index), 0);
        for size in [13, 16, 20, 24] {
            cx.update(|_, cx| {
                settings::SettingsStore::update_global(cx, |store, cx| {
                    store
                        .set_user_settings(&format!(r#"{{"workbench_font_size":{size}}}"#), cx)
                        .unwrap();
                })
            });
            picker.update(cx, |_, cx| cx.notify());
            for scale in [1., 1.25, 1.5, 2.] {
                cx.simulate_scale_factor_change(scale);
                cx.run_until_parked();
                let (rows, row_height) = picker.update_in(cx, |p, window, cx| {
                    (
                        p.visible_rows(window, cx),
                        WorkbenchStyle::picker_row_height(cx),
                    )
                });
                assert_eq!(row_height, px(2. * size as f32));
                assert_eq!(
                    cx.debug_bounds("font-menu-list").unwrap().size.height,
                    row_height * rows as f32
                );
                cx.simulate_keystrokes("pagedown");
                assert_eq!(picker.read_with(cx, |p, _| p.selected_index), rows);
                cx.simulate_keystrokes("pageup");
            }
        }
    }
}
