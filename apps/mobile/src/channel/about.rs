use std::mem::take;

use ferristube_backend::{Word, unless_offline, word};
use ferristube_innertube::ChannelAbout;
use ferristube_text as text;
use ferristube_ui::ChannelDetails;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, ScrollHandle, SharedString, Task, Window, div, px};
use log::Level;

use super::ChannelPage;
use crate::destination::{Destination, PageEvent};
use crate::letters::Grows;
use crate::press::Touchable;
use crate::report::report;
use crate::slide_up::{SlideUp, is_up};
use crate::soon::wide_button;
use crate::tabs::bar_height;

// Guessed, and the same as for a video's description.
const SIDE: f32 = 16.0;
const FACT: f32 = 40.0;
const LINK: f32 = 56.0;

// What the channel says about itself, in a sheet over its page.
pub struct About {
    pub panel: SlideUp,
    pub description: Option<SharedString>,
    // For the rest, which is only asked for when someone wants to see it.
    pub token: Option<String>,
    details: Option<ChannelDetails>,
    has_failed: bool,
    scroll: ScrollHandle,
    load: Option<Task<()>>,
}

impl About {
    pub fn new() -> Self {
        Self {
            panel: SlideUp::new(),
            description: None,
            token: None,
            details: None,
            has_failed: false,
            scroll: ScrollHandle::new(),
            load: None,
        }
    }

    fn set(&mut self, mut about: ChannelAbout) {
        if let Some(description) = take(&mut about.description) {
            self.description = Some(description.into());
        }
        self.details = Some(about.into());
    }
}

impl ChannelPage {
    pub(super) fn open_about(&mut self, cx: &mut Context<Self>) {
        self.about.panel.open(cx);
        if self.about.details.is_none() && self.about.load.is_none() {
            self.load_about(cx);
        }
        cx.notify();
    }

    fn load_about(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.about.token.clone() else { return };
        self.about.has_failed = false;
        let youtube = self.backend.youtube.clone();
        let about = self.backend.run(async move { youtube.channel_about(&token).await });
        self.about.load = Some(cx.spawn(async move |this, cx| {
            let about = about.await;
            let _ = this.update(cx, |this, cx| {
                this.about.load = None;
                match about {
                    Ok(about) => this.about.set(about),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the channel's details didn't load: {error:#}");
                        this.about.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn follow_link(&mut self, index: usize, cx: &mut Context<Self>) {
        let links = self.about.details.as_ref().map(|details| &details.links);
        let Some(url) = links.and_then(|links| links.get(index)).map(|link| link.url.to_string()) else { return };
        self.about.panel.close(cx);
        cx.emit(PageEvent::Go(Destination::at(&url).unwrap_or(Destination::Outside(url))));
        cx.notify();
    }

    fn render_details(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let content = div().flex().flex_col();
        let Some(details) = &self.about.details else {
            return if self.about.has_failed {
                let again = wide_button("try-again", text::common::TRY_AGAIN.get(), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.load_about(cx)));
                content.items_center().gap_4().pt_4().child(text::common::NOT_LOADED.get()).child(again)
            } else if self.about.load.is_some() {
                content.pt_4().gap_3().children((0..3).map(|_| div().h(px(16.0)).rounded(px(4.0)).bg(theme.chip)))
            } else {
                content
            };
        };
        let links = details.links.iter().enumerate().map(|(index, link)| {
            div()
                .id(("link", index))
                .role(Role::Link)
                .aria_label(link.title.clone())
                .tall(LINK)
                .flex()
                .flex_col()
                .justify_center()
                .ripples(theme)
                .on_click(cx.listener(move |this, _, _, cx| this.follow_link(index, cx)))
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(link.title.clone()))
                .child(div().truncate().text_color(theme.link).child(link.label.clone()))
        });
        let facts = details.facts.iter().map(|(icon, text)| {
            div()
                .min_h(px(FACT))
                .flex()
                .items_center()
                .gap_4()
                .child(icon.view(24.0, theme.text))
                .child(div().min_w_0().truncate().child(text.clone()))
        });
        content
            .children(
                details
                    .biography
                    .clone()
                    .map(|biography| div().child(heading(word(Word::Biography, cx))).child(biography)),
            )
            .when(!details.links.is_empty(), |content| content.child(heading(word(Word::Links, cx))).children(links))
            .child(heading(word(Word::MoreInfo, cx)))
            .children(facts)
            .children(details.report.clone().map(|form| {
                div()
                    .id("report-channel")
                    .role(Role::Button)
                    .aria_label(text::channel::REPORT.get())
                    .min_h(px(FACT))
                    .flex()
                    .items_center()
                    .gap_4()
                    .ripples(theme)
                    .child(Icon::ReportHistory.view(24.0, theme.text))
                    .child(text::channel::REPORT.get())
                    .on_click(move |_, _, cx| report(form.clone(), cx))
            }))
    }

    pub(super) fn render_about(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.about.panel.is_there() {
            return None;
        }
        let theme = cx.global::<Theme>();
        let text = self.about.description.clone().unwrap_or_else(|| text::channel::NO_DESCRIPTION.get().into());
        let body = div()
            .id("about-text")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.about.scroll)
            .child(
                div()
                    .px(px(SIDE))
                    .pb(px(SIDE) + bar_height(window))
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(text)
                    .child(self.render_details(theme, cx)),
            );
        let title = self.name.clone().unwrap_or_else(|| text::channel::ABOUT.get().into());
        let is_at_top = is_up(&self.about.scroll);
        self.about.panel.view(
            title,
            body.into_any_element(),
            is_at_top,
            |page: &mut Self| &mut page.about.panel,
            window,
            cx,
        )
    }
}

fn heading(text: impl Into<SharedString>) -> Div {
    div().pt_6().pb_2().text_size(px(18.0)).line_height(px(24.0)).font_weight(FontWeight::BOLD).child(text.into())
}
