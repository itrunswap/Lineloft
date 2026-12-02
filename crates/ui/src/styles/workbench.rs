use gpui::{App, Hsla, Pixels, Rems, px};
use theme::ActiveTheme;

use crate::{ButtonSize, LabelSize};

pub struct WorkbenchStyle;

impl WorkbenchStyle {
    /// Scale the Fleet hit area and its contents together. Compact text keeps the normal target size.
    pub fn scaled(size: Pixels, cx: &App) -> Pixels {
        theme::theme_settings(cx)
            .workbench_font_size(cx)
            .map_or(size, |font| (size * (font / px(13.)).max(1.)).ceil())
    }

    pub fn label_size(cx: &App) -> Rems {
        crate::TextSize::Default.rems(cx)
    }

    pub fn label_size_or(classic_size: LabelSize, cx: &App) -> LabelSize {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            LabelSize::Custom(Self::label_size(cx))
        } else {
            classic_size
        }
    }

    pub fn title_bar_button_size(cx: &App) -> ButtonSize {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            ButtonSize::Medium
        } else {
            ButtonSize::Default
        }
    }

    pub fn outlined_border(cx: &App) -> Hsla {
        let colors = cx.theme().colors();
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            colors.border
        } else {
            colors.border_variant
        }
    }

    pub fn collapsed_path_separator(platform_separator: &'static str, cx: &App) -> &'static str {
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            "/"
        } else {
            platform_separator
        }
    }

    pub fn selected_result_background(cx: &App) -> Hsla {
        let colors = cx.theme().colors();
        if settings::ActiveWorkbenchUi::is_fleet(cx) {
            colors.element_selection_background
        } else {
            colors.ghost_element_selected
        }
    }

    pub fn row_height(cx: &App) -> Pixels {
        Self::scaled(px(28.), cx)
    }
    pub fn picker_row_height(cx: &App) -> Pixels {
        Self::scaled(px(26.), cx)
    }
    pub fn navigation_row_height(cx: &App) -> Pixels {
        Self::scaled(px(32.), cx)
    }
    pub const ITEM_RADIUS: Pixels = px(4.);

    pub fn tab_colors(selected: bool, focused: bool, cx: &App) -> (Hsla, Hsla, Hsla) {
        let colors = cx.theme().colors();
        if !selected {
            (
                gpui::transparent_black(),
                gpui::transparent_black(),
                colors.tab_inactive_foreground,
            )
        } else if focused {
            (
                colors.tab_focused_background,
                colors.tab_focused_border,
                colors.tab_active_foreground,
            )
        } else {
            (
                colors.tab_active_background,
                colors.tab_active_border,
                colors.tab_active_foreground,
            )
        }
    }

    pub fn selected_button_background(cx: &App) -> Hsla {
        cx.theme().colors().tab_focused_background
    }

    pub fn selected_button_border(cx: &App) -> Hsla {
        cx.theme().colors().tab_focused_border
    }
}
