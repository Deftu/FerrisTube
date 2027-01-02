mod overlay_rows;

use ferristube_extension::{Info, Options};
use ferristube_innertube::Question;
use ferristube_overlay::INFO as OVERLAY;
use ferristube_streamer::INFO as STREAMER;
use ferristube_tidy::INFO as TIDY;
use gpui::prelude::*;
use gpui::{App, Context, Direction, Div, FontWeight, SharedString, Window, div, px};

pub use self::overlay_rows::ADDRESS;
use super::SettingsPage;
use super::buttons::button;
use super::rows::card;
use crate::extensions::{Extensions, is_on};
use crate::form::link;
use crate::settings::Settings;
use crate::streamer::Streamer;
use crate::theme::Theme;

pub const MAIN_SWITCH: &str = "extension-switch";
pub const STREAMER_NOW: (&str, &str) = ("streamer-now", "On right now");
pub const SHOW_EVERYTHING: (&str, &str) = ("show-everything", "Show everything again");

impl SettingsPage {
    fn switch_extension(info: &'static Info, cx: &mut Context<Self>) {
        let was_on = is_on(info, &cx.global::<Settings>().extensions);
        Extensions::change(info, |choices| choices.is_on = Some(!was_on), cx);
        cx.global::<Settings>().save(cx);
        cx.notify();
    }

    pub(super) fn render_extension(
        &self,
        info: &'static Info,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let is_on = is_on(info, &cx.global::<Settings>().extensions);
        let name = SharedString::from(format!("Use {}", info.name));
        let hint = (!is_on && !info.options.is_empty())
            .then_some("It's off. What you choose below counts once you turn it on.");
        let switch = self
            .switch_row(MAIN_SWITCH, name, hint, is_on, true, theme, cx)
            .text_size(px(16.0))
            .font_weight(FontWeight::MEDIUM)
            .on_click(cx.listener(move |_, _, _, cx| Self::switch_extension(info, cx)));
        div()
            .child(div().text_color(theme.text_secondary).child(info.description))
            .children(info.credit.map(|credit| render_credit(info, credit, theme)))
            .child(div().mt_4().p_1().rounded(px(12.0)).bg(theme.chip).child(switch))
            .when(is_on && info.id == STREAMER.id, |page| page.child(self.render_streamer_now(theme, cx)))
            .when(is_on && info.id == OVERLAY.id, |page| {
                page.children(Self::render_overlay_preview(theme, cx)).children(self.render_overlay_address(theme, cx))
            })
            .when(!info.options.is_empty(), |page| page.child(self.render_options(info, theme, window, cx)))
            .when(info.id == TIDY.id, |page| page.child(self.render_show_everything(theme, cx)))
    }

    fn render_streamer_now(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (id, name) = STREAMER_NOW;
        let streamer = cx.global::<Streamer>();
        let (is_on, is_by_itself) = (streamer.is_on(), streamer.is_on_by_itself());
        let hint = match is_by_itself {
            true => "A program for streaming is running.",
            false => "This switch is in the account menu too, and you can give it a key under Shortcuts.",
        };
        let switch = self
            .switch_row(id, name, Some(hint), is_on, true, theme, cx)
            .on_click(move |_, _, cx| Streamer::set(!is_on, cx));
        div().mt_4().child(card(theme).child(switch))
    }

    fn render_show_everything(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (id, name) = SHOW_EVERYTHING;
        let button = self.reachable(button(id, name, theme), id, true).on_click(cx.listener(|this, _, window, cx| {
            let question = Question {
                title: "Show everything again?".into(),
                lines: vec![
                    "This turns off every option on this page. Your lists of channels and words are emptied too."
                        .into(),
                ],
                answer: "Show everything".into(),
            };
            let show = |_: &mut Window, cx: &mut App| {
                Extensions::change(&TIDY, |choices| choices.options = Options::default(), cx);
                cx.global::<Settings>().save(cx);
            };
            this.confirm.update(cx, |confirm, cx| confirm.ask(question, show, window, cx));
        }));
        self.marked(div().relative().mt_6().flex().child(button), id, theme, cx)
    }
}

fn render_credit(info: &Info, (name, url): (&'static str, &'static str), theme: &Theme) -> Div {
    let is_code = info.id == ferristube_ambient::INFO.id;
    let credit = div()
        .pt_1()
        // One sentence in pieces.
        .direction(Direction::LeftToRight)
        .flex()
        .flex_wrap()
        .items_center()
        .text_color(theme.text_secondary)
        .child(if is_code { "Based on" } else { "Data from" })
        .child(link("credit", name, url, theme).ml_1())
        .children(info.license.map(|(name, url)| {
            let license = link("credit-license", name, url, theme).ml_1();
            div().ml_1().flex().items_center().child("under").child(license)
        }));
    div().flex().child(credit)
}
