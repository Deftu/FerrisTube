use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use ferristube_wasm::TextStyle;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FontWeight, ObjectFit, Role, SharedString, Stateful, Window,
    div, img, px, relative,
};

use super::{Act, CardView, PartView, Parts, RowView, Source, UserExtension, UserExtensions};
use crate::letters::Grows;
use crate::press::Touchable;
use crate::sheet::{Entry, Menu, Sheet};
use crate::top_bar::icon_button;

// As the card with the comments has them.
const SIDE: f32 = 12.0;
const RADIUS: f32 = 12.0;
const BETWEEN: f32 = 7.0;
const HEAD: f32 = 48.0;
const ICON: f32 = 24.0;
const PICTURE: f32 = 160.0;
const ROW: f32 = 40.0;
const ROW_SIDE: f32 = 8.0;
const BUTTON: f32 = 36.0;
// An extension can have hundreds of rows. A list that scrolls within the page would catch every finger, so this many show,
// and more after a press.
const FEW_ROWS: usize = 6;
const MORE_ROWS: usize = 30;

// What extensions show, below the video.
pub struct Cards {
    // How many rows of a list the person wants to see. The key is where the list is.
    rows: HashMap<Place, usize>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Place {
    extension: SharedString,
    card: SharedString,
    part: usize,
}

impl Cards {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&UserExtensions::of(cx), |_, _, cx| cx.notify()).detach();
        Self { rows: HashMap::new() }
    }

    fn render_card(
        &self,
        extension: &UserExtension,
        (card, parts): (&CardView, &Parts),
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let is_folded = UserExtensions::preference(&extension.id, cx).is_folded;
        let (folded, offered) = (extension.id.clone(), (extension.id.clone(), extension.name.clone()));
        let title = if card.title.is_empty() { &extension.name } else { &card.title };
        let by = (card.title != extension.name && !card.title.is_empty()).then(|| extension.name.clone());
        let head = div()
            .id("fold")
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_expanded(!is_folded)
            .flex_1()
            .min_w_0()
            .tall(HEAD)
            .pl(px(SIDE))
            .flex()
            .items_center()
            .gap(px(8.0))
            .ripples(theme)
            .on_click(move |_, _, cx| {
                UserExtensions::of(cx).update(cx, |extensions, cx| {
                    extensions.prefer(&folded, |preference| preference.is_folded = !is_folded, cx);
                });
            })
            .child(img(extension.icon.clone()).flex_none().size(px(ICON)).rounded(px(4.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(title.clone()))
                    .children(by.map(|by| {
                        let line = div().truncate().text_size(px(12.0)).line_height(px(16.0));
                        line.text_color(theme.text_secondary).child(by)
                    })),
            )
            .child(if is_folded { Icon::ExpandMore } else { Icon::ExpandLess }.view(24.0, theme.text));
        let more = icon_button("card-menu", Icon::More, "More", 24.0, theme)
            .on_click(move |_, _, cx| offer(&offered.0, &offered.1, cx));
        let source = Source { extension: extension.id.clone(), id: card.id.clone() };
        let body = (!is_folded).then(|| {
            let parts = parts.iter().enumerate().map(|(index, part)| self.render_part(&source, index, part, theme, cx));
            div().w_full().px(px(SIDE)).pb(px(SIDE)).flex().flex_col().gap_2().children(parts)
        });
        div()
            .id(ElementId::from(SharedString::from(format!("{}:{}", extension.id, card.id))))
            .mx(px(SIDE))
            .mt(px(BETWEEN))
            .rounded(px(RADIUS))
            .overflow_hidden()
            .bg(theme.chip)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(div().flex().items_center().child(head).child(more))
            .children(body)
    }

    fn render_part(
        &self,
        source: &Source,
        index: usize,
        part: &PartView,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        match part {
            PartView::Text { text, style } => div()
                .map(|line| match style {
                    TextStyle::Normal => line,
                    TextStyle::Strong => line.font_weight(FontWeight::MEDIUM),
                    TextStyle::Quiet => line.text_color(theme.text_secondary),
                })
                .child(text.clone())
                .into_any_element(),
            // Its height is fixed, so that nothing moves when it has loaded.
            PartView::Picture { image, description } => div()
                .id(("picture", index))
                .w_full()
                .h(px(PICTURE))
                .flex()
                .justify_center()
                .overflow_hidden()
                .aria_label(description.clone())
                .child(img(image.clone()).h(px(PICTURE)).max_w_full().object_fit(ObjectFit::Contain))
                .into_any_element(),
            PartView::Rows(rows) => self.render_rows(source, index, rows, theme, cx).into_any_element(),
            PartView::Progress { label, value } => {
                let fill = value.map(|value| div().h_full().w(relative(value)).rounded_full().bg(theme.text));
                let track = div().w_full().h(px(4.0)).rounded_full().bg(theme.chip_hover).children(fill);
                let label = (!label.is_empty()).then(|| div().truncate().child(label.clone()));
                div().w_full().flex().flex_col().gap_1().children(label).child(track).into_any_element()
            }
            PartView::Button { label, act, is_link } => {
                let button = div()
                    .id(("button", index))
                    .role(if *is_link { Role::Link } else { Role::Button })
                    .aria_label(label.clone())
                    .max_w_full()
                    .tall(BUTTON)
                    .flex()
                    .items_center()
                    .gap_1()
                    .font_weight(FontWeight::MEDIUM)
                    .lights_up(theme)
                    .on_click(presses(source, act))
                    .map(|button| {
                        if *is_link {
                            button.rounded(px(4.0)).text_color(theme.link)
                        } else {
                            button.px(px(14.0)).rounded_full().bg(theme.chip_hover)
                        }
                    })
                    .child(div().min_w_0().truncate().child(label.clone()))
                    .children(act.site().map(|_| Icon::External.view(16.0, theme.text)));
                // Where it leads is always there to read.
                let site = act.site().map(|site| {
                    let line = div().min_w_0().truncate().text_size(px(12.0));
                    line.text_color(theme.text_secondary).child(site.clone())
                });
                div().w_full().flex().items_center().gap_2().child(button).children(site).into_any_element()
            }
        }
    }

    fn render_rows(
        &self,
        source: &Source,
        index: usize,
        rows: &Rc<[RowView]>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let place = Place { extension: source.extension.clone(), card: source.id.clone(), part: index };
        let wanted = self.rows.get(&place).copied().unwrap_or(FEW_ROWS);
        let shown = shown(rows, wanted);
        let has_more = shown.len() < rows.len();
        let start = shown.start;
        let rows = rows[shown].iter().enumerate().map(|(at, row)| render_row(source, start + at, row, theme));
        let more = has_more.then(|| {
            div()
                .id("more-rows")
                .role(Role::Button)
                .aria_label(word(Word::ShowMore, cx))
                .tall(ROW)
                .px(px(ROW_SIDE))
                .flex()
                .items_center()
                .font_weight(FontWeight::MEDIUM)
                .ripples(theme)
                .child(word(Word::ShowMore, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    *this.rows.entry(place.clone()).or_insert(FEW_ROWS) += MORE_ROWS;
                    cx.notify();
                }))
        });
        // So that their words begin where the other parts do.
        div().id(("rows", index)).mx(px(-ROW_SIDE)).flex().flex_col().children(rows).children(more)
    }
}

// As many as the person wants, around the one that counts now.
fn shown(rows: &[RowView], wanted: usize) -> Range<usize> {
    let wanted = wanted.min(rows.len());
    let current = rows.iter().position(|row| row.is_current).unwrap_or(0);
    let start = current.saturating_sub(1).min(rows.len() - wanted);
    start..start + wanted
}

fn render_row(source: &Source, place: usize, row: &RowView, theme: &Theme) -> Stateful<Div> {
    let detail = row
        .detail
        .clone()
        .map(|detail| div().flex_none().max_w(relative(0.5)).truncate().text_color(theme.text_secondary).child(detail));
    let base = div()
        .id(("row", place))
        .w_full()
        .tall(ROW)
        .px(px(ROW_SIDE))
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(8.0))
        .when(row.is_current, |base| base.bg(theme.chip_hover).font_weight(FontWeight::MEDIUM))
        .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
        .children(detail);
    let Some(act) = &row.act else { return base };
    let site = act.site().map(|site| {
        let line = div().max_w(relative(0.4)).truncate().text_size(px(12.0)).text_color(theme.text_secondary);
        line.child(site.clone())
    });
    base.role(Role::Button)
        .aria_label(row.title.clone())
        .ripples(theme)
        .children(site)
        .children(act.site().map(|_| Icon::External.view(16.0, theme.text_secondary)))
        .on_click(presses(source, act))
}

fn presses(source: &Source, act: &Act) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (source, act) = (source.clone(), act.clone());
    move |_, _, cx| {
        UserExtensions::of(cx).update(cx, |extensions, cx| extensions.act(&source, &act, cx));
    }
}

fn offer(id: &SharedString, name: &SharedString, cx: &mut App) {
    let (hidden, off) = (id.clone(), id.clone());
    let hide = move |_: &mut Window, cx: &mut App| {
        UserExtensions::of(cx).update(cx, |extensions, cx| {
            extensions.prefer(&hidden, |preference| preference.is_hidden = true, cx);
        });
    };
    let turn_off = move |_: &mut Window, cx: &mut App| {
        UserExtensions::of(cx).update(cx, |extensions, cx| extensions.turn(&off, false, cx));
    };
    let menu = Menu {
        title: Some(name.clone()),
        note: Some("The settings bring both back.".into()),
        entries: vec![
            Entry::new(Icon::Close, "Hide its cards", Rc::new(hide)),
            Entry::new(Icon::Extension, "Turn it off", Rc::new(turn_off)),
        ],
        ..Menu::default()
    };
    Sheet::ask(menu, cx);
}

impl Render for Cards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let theme = cx.global::<Theme>();
        let extensions = UserExtensions::get(cx).all().iter();
        let cards = extensions.flat_map(|extension| extension.cards(cx).map(move |card| (extension, card)));
        let cards: Vec<_> = cards.map(|(extension, card)| self.render_card(extension, card, theme, cx)).collect();
        div().w_full().children(cards)
    }
}
