use std::rc::Rc;

use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Pixels, Role, Window, div, px};

// Without what the system has below them.
pub const TABS: f32 = 48.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Home,
    Shorts,
    Subscriptions,
    You,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Home, Self::Shorts, Self::Subscriptions, Self::You];

    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Shorts => "Shorts",
            Self::Subscriptions => "Subscriptions",
            Self::You => "You",
        }
    }

    pub fn icon(self, is_open: bool) -> Icon {
        match (self, is_open) {
            (Self::Home, true) => Icon::HomeFilled,
            (Self::Home, false) => Icon::Home,
            (Self::Shorts, true) => Icon::ShortsFilled,
            (Self::Shorts, false) => Icon::Shorts,
            (Self::Subscriptions, true) => Icon::SubscriptionsFilled,
            (Self::Subscriptions, false) => Icon::Subscriptions,
            (Self::You, _) => Icon::Account,
        }
    }
}

pub fn tab_bar(open: Tab, below: Pixels, theme: &Theme, on_open: impl Fn(Tab, &mut Window, &mut App) + 'static) -> Div {
    let on_open = Rc::new(on_open);
    let tabs = Tab::ALL.map(|tab| {
        let on_open = on_open.clone();
        let is_open = tab == open;
        let pressed = theme.chip;
        div()
            .id(tab.name())
            .role(Role::Tab)
            .aria_label(tab.name())
            .aria_selected(is_open)
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .active(move |tab| tab.bg(pressed))
            .on_click(move |_, window, cx| on_open(tab, window, cx))
            .child(tab.icon(is_open).view(24.0, theme.text))
            .child(
                div()
                    .text_size(px(10.0))
                    .line_height(px(12.0))
                    .when(is_open, |name| name.font_weight(FontWeight::MEDIUM))
                    .child(tab.name()),
            )
    });
    div()
        .flex_none()
        .w_full()
        .h(px(TABS) + below)
        .pb(below)
        .flex()
        .bg(theme.background)
        .border_t_1()
        .border_color(theme.chip)
        .children(tabs)
}
