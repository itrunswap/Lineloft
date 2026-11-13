use gpui::{App, Hsla, Pixels, Rems, px, rems};
use theme::ActiveTheme;

pub struct WorkbenchStyle;

impl WorkbenchStyle {
    pub const LABEL_SIZE: Rems = rems(13. / 15.);
    pub const ROW_HEIGHT: Pixels = px(28.);
    pub const PICKER_ROW_HEIGHT: Pixels = px(26.);
    pub const NAVIGATION_ROW_HEIGHT: Pixels = px(32.);
    pub const FIELD_HEIGHT: Pixels = px(28.);
    pub const ITEM_RADIUS: Pixels = px(4.);

    pub fn selected_button_background(cx: &App) -> Hsla {
        let colors = cx.theme().colors();
        colors
            .element_background
            .blend(colors.element_selection_background.opacity(0.5))
    }

    pub fn selected_button_border(cx: &App) -> Hsla {
        cx.theme().colors().border_selected.opacity(0.65)
    }
}
