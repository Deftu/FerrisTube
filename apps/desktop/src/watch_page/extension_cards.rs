use gpui::prelude::*;
use gpui::{App, ClickEvent, Context, Div, EventEmitter, FontWeight, Subscription, Window, div, img, px};

use crate::context_menu::ContextMenu;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::theme::Theme;
use crate::tooltip::tooltip;
use crate::user_extensions::{CardPlace, PartStyle, Source, UserExtension, UserExtensions, render_parts};

const HEADER: f32 = 44.0;
const BUTTON: f32 = 32.0;

// What extensions show beside the video, or below it. A view of its own, because it changes more often than the page.
pub struct ExtensionCards {
    _extensions: Subscription,
}

impl EventEmitter<PageEvent> for ExtensionCards {}

impl ExtensionCards {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { _extensions: cx.observe(&UserExtensions::of(cx), |_, _, cx| cx.notify()) }
    }

    pub fn is_shown(cx: &App) -> bool {
        UserExtensions::get(cx).has_beside(cx)
    }

    fn render_panel(index: usize, extension: &UserExtension, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let is_folded = UserExtensions::preference(&extension.id, cx).is_folded_beside;
        let hover = theme.chip;
        let button = |id: &'static str, icon: Icon, label: &'static str| {
            focusable(id, theme)
                .size(px(BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .hover(move |style| style.bg(hover))
                .tooltip(tooltip(label))
                .aria_label(label)
                .child(icon.view(20.0, theme.text))
        };
        let (about, folded) = (extension.id.clone(), extension.id.clone());
        let (fold_icon, fold_label) = if is_folded { (Icon::ExpandMore, "Unfold") } else { (Icon::ExpandLess, "Fold") };
        let header = div()
            .h(px(HEADER))
            .pl_3()
            .pr_1()
            .flex()
            .items_center()
            .gap_2()
            .child(img(extension.icon.clone()).flex_none().size(px(18.0)).rounded(px(4.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child(extension.name.clone()),
            )
            .child(button("more", Icon::More, "More").on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let menu = ContextMenu::extension(event.position(), &about, false, cx);
                cx.emit(PageEvent::Menu(menu));
            })))
            .child(button("fold", fold_icon, fold_label).on_click(move |_, _, cx| {
                UserExtensions::of(cx).update(cx, |extensions, cx| {
                    extensions.prefer(&folded, |preference| preference.is_folded_beside = !is_folded, cx);
                });
            }));
        let cards = extension.cards_in(CardPlace::Beside, cx).filter(|_| !is_folded).enumerate();
        let cards = cards.map(|(index, (card, parts))| {
            let source = Source { extension: extension.id.clone(), id: card.id.clone() };
            div()
                .id(("card", index))
                .w_full()
                .px_3()
                .pb_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(card.title.clone()),
                )
                .child(render_parts(&source, parts, PartStyle { theme, is_small: false }))
        });
        div()
            .id(("extension", index))
            .w_full()
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.outline)
            .child(header)
            .children(cards)
    }
}

impl Render for ExtensionCards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let shown = UserExtensions::get(cx).all().iter();
        let shown = shown.filter(|extension| extension.cards_in(CardPlace::Beside, cx).next().is_some()).enumerate();
        let panels: Vec<_> = shown.map(|(index, extension)| Self::render_panel(index, extension, theme, cx)).collect();
        column().children(panels)
    }
}

fn column() -> Div {
    div().w_full().flex().flex_col().gap_4().text_size(px(14.0)).line_height(px(20.0))
}
