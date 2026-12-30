use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Role, SharedString, Stateful, Window, div, px, rgb};

// Measured on YouTube's app for Android: the middle of the bar. What is drawn of the logo is 19 high, and of search 20.
pub const TOP_BAR: f32 = 48.0;
const LOGO: f32 = 20.5;
const SEARCH: f32 = 27.5;
const ORANGE: u32 = 0xf4511e;

pub fn top_bar(theme: &Theme, on_search: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    div()
        .w_full()
        .h(px(TOP_BAR))
        .pl(px(12.0))
        .flex()
        .items_center()
        .gap_2()
        .child(Icon::Logo.view(LOGO, rgb(ORANGE)))
        .child(div().flex_1().text_size(px(18.0)).font_weight(FontWeight::BOLD).child("FerrisTube"))
        .child(
            icon_button("search", Icon::Search, "Search", SEARCH, theme)
                .on_click(move |_, window, cx| on_search(window, cx)),
        )
}

// For a page that opened over another one.
pub fn title_bar(title: SharedString, theme: &Theme, on_back: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    let back = icon_button("back", Icon::Back, "Back", 24.0, theme).on_click(move |_, window, cx| on_back(window, cx));
    let title = div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::MEDIUM).child(title);
    div().w_full().h(px(TOP_BAR)).pr(px(12.0)).flex().items_center().child(back).child(title)
}

pub fn icon_button(id: &'static str, icon: Icon, label: &'static str, size: f32, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .size(px(TOP_BAR))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .active(move |button| button.bg(pressed))
        .child(icon.view(size, theme.text))
}
