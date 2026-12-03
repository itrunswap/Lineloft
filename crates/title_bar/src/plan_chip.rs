use cloud_api_types::Plan;
use ui::{Chip, prelude::*};

/// A [`Chip`] that displays a [`Plan`].
#[derive(IntoElement)]
pub struct PlanChip {
    plan: Plan,
}

impl PlanChip {
    pub fn new(plan: Plan) -> Self {
        Self { plan }
    }
}

impl RenderOnce for PlanChip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let free_chip_bg = cx
            .theme()
            .colors()
            .editor_background
            .opacity(0.5)
            .blend(cx.theme().colors().text_accent.opacity(0.05));

        let pro_chip_bg = cx
            .theme()
            .colors()
            .editor_background
            .opacity(0.5)
            .blend(cx.theme().colors().text_accent.opacity(0.2));

        let (plan_name, label_color, bg_color) = match self.plan {
            Plan::LineloftFree => ("Free", Color::Default, free_chip_bg),
            Plan::LineloftProTrial => ("Pro Trial", Color::Accent, pro_chip_bg),
            Plan::LineloftPro => ("Pro", Color::Accent, pro_chip_bg),
            Plan::LineloftBusiness => ("Business", Color::Accent, pro_chip_bg),
            Plan::LineloftVip => ("VIP", Color::Accent, pro_chip_bg),
            Plan::LineloftStudent => ("Student", Color::Accent, pro_chip_bg),
        };

        Chip::new(plan_name.to_string())
            .bg_color(bg_color)
            .label_color(label_color)
    }
}
