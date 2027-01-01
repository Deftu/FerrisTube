use ferristube_backend::{Word, word};
use ferristube_innertube::FeedKind;
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{Context, Div, Entity, EventEmitter, SharedString, Window, div, px};
use jiff::ZonedDateTime;

use crate::accounts::Entry;
use crate::backend::Backend;
use crate::browser::open_in_browser;
use crate::buttons::{BUTTON, BUTTON_ICON, pill};
use crate::cards::avatar;
use crate::cleanup_page::ListName;
use crate::extensions::hides;
use crate::feed_view::{MARGIN, list_width};
use crate::fonts::Headline;
use crate::form::focusable;
use crate::guide::page_width;
use crate::history_column::HistoryColumn;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::settings::Settings;
use crate::streamer::{YOU, covers};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const STUDIO: &str = "https://studio.youtube.com";
const RECAP: &str = "https://www.youtube.com/recap";
const RECAP_MONTH: i8 = 12;
const PICTURE: f32 = 72.0;

// Scrolls along above a feed, with what can be done there.
pub struct FeedHeading {
    kind: FeedKind,
    column: Option<Entity<HistoryColumn>>,
    // Only for the page about the person.
    me: Option<Entry>,
}

pub enum HeadingEvent {
    NewPlaylist,
    LayoutChanged,
}

impl EventEmitter<PageEvent> for FeedHeading {}
impl EventEmitter<HeadingEvent> for FeedHeading {}

impl FeedHeading {
    pub fn new(kind: FeedKind, column: Option<Entity<HistoryColumn>>) -> Self {
        Self { kind, column, me: None }
    }

    fn show_as_list(&mut self, is_list: bool, cx: &mut Context<Self>) {
        if cx.global::<Settings>().subscriptions_as_list != is_list {
            cx.global_mut::<Settings>().subscriptions_as_list = is_list;
            cx.global::<Settings>().save(cx);
            cx.emit(HeadingEvent::LayoutChanged);
            cx.notify();
        }
    }

    // The accounts can load after the page.
    fn render_me(&mut self, theme: &Theme, cx: &Context<Self>) -> Div {
        if self.me.as_ref().is_none_or(|me| me.key.is_none()) {
            self.me = Entry::current(cx.global::<Backend>());
        }
        let is_covered = covers(Cover::Account, cx);
        let me = self.me.as_ref().filter(|_| !is_covered);
        let name = me.map_or_else(|| YOU.into(), |me| me.name.clone());
        let facts = me.and_then(|me| {
            let facts: Vec<&str> = [&me.handle, &me.detail].into_iter().flatten().map(AsRef::as_ref).collect();
            (!facts.is_empty()).then(|| SharedString::from(facts.join(" • ")))
        });
        let channel = self.me.as_ref().and_then(|me| me.channel_id.clone()).map(|id| {
            pill("view-channel", theme)
                .child("View channel")
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Place::channel(id.to_string())))))
        });
        // The website has it from late November until the end of the year.
        let recap = (ZonedDateTime::now().date().month() == RECAP_MONTH).then(|| {
            pill("recap", theme)
                .child("Your Recap")
                .child(Icon::External.view(20.0, theme.text))
                .on_click(|_, _, cx| open_in_browser(RECAP, cx))
        });
        let text = div()
            .min_w_0()
            .child(div().text_size(px(36.0)).line_height(px(50.0)).headline().truncate().child(name))
            .children(facts.map(|facts| {
                let facts = div().truncate().text_color(theme.text_secondary).child(facts);
                facts.text_size(px(14.0)).line_height(px(20.0))
            }));
        div()
            .flex()
            .items_center()
            .gap_4()
            .when(!hides(Part::ChannelPictures, cx), |line| {
                line.child(avatar(me.and_then(|me| me.photo.as_ref()), PICTURE, theme))
            })
            .child(div().flex_1().min_w_0().child(text))
            .child(div().flex().flex_wrap().justify_end().gap_2().children(channel).children(recap))
    }

    // The subscriptions have no heading, only this line.
    fn render_subscriptions(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_list = cx.global::<Settings>().subscriptions_as_list;
        let hover = theme.chip_hover;
        let layout = |id, icon: Icon, label, is_on: bool| {
            focusable(id, theme)
                .size(px(BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .when(is_on, |button| button.bg(theme.chip))
                .hover(move |style| style.bg(hover))
                .aria_label(label)
                .tooltip(tooltip(label))
                .child(icon.view(24.0, if is_on { theme.text } else { theme.text_secondary }))
        };
        let grid = layout("as-grid", Icon::GridView, "Show as grid", !is_list)
            .on_click(cx.listener(|this, _, _, cx| this.show_as_list(false, cx)));
        let list = layout("as-list", Icon::ListView, "Show as list", is_list)
            .on_click(cx.listener(|this, _, _, cx| this.show_as_list(true, cx)));
        let clean_up = pill("clean-up", theme).child("Clean up").on_click(cx.listener(|_, _, _, cx| {
            cx.emit(PageEvent::Go(Place::Cleanup(ListName::Subscriptions)));
        }));
        div().flex().items_center().justify_end().gap_1().child(grid).child(list).child(clean_up.ml_2())
    }
}

impl Render for FeedHeading {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &cx.global::<Theme>().clone();
        if self.kind == FeedKind::You {
            return div().w_full().px(px(MARGIN)).pt_6().child(self.render_me(theme, cx));
        }
        let column = self.column.as_ref();
        let side = column.map_or(0.0, |column| column.read(cx).side(window, cx));
        let page = page_width(window, cx) - 2.0 * MARGIN - side;
        let is_grid = match self.kind {
            FeedKind::Playlists => true,
            FeedKind::Subscriptions => !cx.global::<Settings>().subscriptions_as_list,
            _ => false,
        };
        let width = if is_grid { page } else { list_width(window, cx).min(page) };
        let heading: SharedString = match self.kind {
            FeedKind::Subscriptions => {
                let line = self.render_subscriptions(theme, cx);
                return div().w_full().pt_4().child(line.w(px(width)).mx_auto());
            }
            FeedKind::Home | FeedKind::You => return div(),
            FeedKind::History => "Watch history".into(),
            FeedKind::Playlists => word(Word::Playlists, cx),
            FeedKind::YourVideos => "Your videos".into(),
        };
        let action = match self.kind {
            FeedKind::Playlists => Some(
                pill("new-playlist", theme)
                    .child(Icon::Add.view(BUTTON_ICON, theme.text))
                    .child("New playlist")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HeadingEvent::NewPlaylist))),
            ),
            // Changing videos is what that website is for.
            FeedKind::YourVideos => Some(
                pill("studio", theme)
                    .child("YouTube Studio")
                    .child(Icon::External.view(20.0, theme.text))
                    .on_click(|_, _, cx| open_in_browser(STUDIO, cx)),
            ),
            _ => None,
        };
        let title = div().text_size(px(36.0)).line_height(px(50.0)).headline().min_w_0().truncate().child(heading);
        let line = div().flex().items_center().justify_between().gap_4().child(title).children(action);
        let above = column.filter(|_| side == 0.0).cloned();
        div()
            .w_full()
            .py_6()
            .child(div().w(px(width)).mx_auto().child(line).children(above.map(|column| div().pt_4().child(column))))
    }
}
