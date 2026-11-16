use std::ops::Range;

use gpui::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, Role, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window, uniform_list,
};
use theme::FontFamilyCache;
use ui::{ListItem, ScrollAxes, Scrollbars, WithScrollbar, WorkbenchStyle, prelude::*};

pub struct FontPicker {
    fonts: Vec<SharedString>,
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
            .key_context("menu")
            .on_action(cx.listener(Self::confirm))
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
            .child(
                div()
                    .id("font-menu-list")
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
                                                .height(WorkbenchStyle::PICKER_ROW_HEIGHT)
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
                        .h(WorkbenchStyle::PICKER_ROW_HEIGHT * self.fonts.len().min(8) as f32)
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
    let mut fonts = FontFamilyCache::global(cx)
        .try_list_font_families()
        .unwrap_or_default();
    if !current_font.is_empty() && !fonts.contains(&current_font) {
        fonts.push(current_font.clone());
    }
    fonts.sort_by_cached_key(|font| font.to_lowercase());
    fonts.dedup();
    let selected_index = fonts
        .iter()
        .position(|font| *font == current_font)
        .unwrap_or(0);
    let scroll_handle = UniformListScrollHandle::new();
    scroll_handle.scroll_to_item(selected_index, ScrollStrategy::Center);
    let focus_handle = cx.focus_handle();
    cx.on_blur(&focus_handle, window, |_, _, cx| cx.emit(DismissEvent))
        .detach();

    FontPicker {
        fonts,
        selected_index,
        focus_handle,
        scroll_handle,
        on_font_changed: Box::new(on_font_changed),
    }
}
