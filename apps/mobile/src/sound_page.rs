use std::rc::Rc;

use ferristube_backend::{Backend, unless_offline};
use ferristube_innertube::{Feed, Layout};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Subscription, Task, Window, div, px};
use log::Level;

use crate::destination::{PageEvent, SoundLink};
use crate::feed_view::{FeedEvent, FeedView, Kind};
use crate::top_bar::title_bar;
use crate::wide::page_insets;

// Other Shorts with the same sound.
pub struct SoundPage {
    backend: Backend,
    sound: Rc<SoundLink>,
    feed: Entity<FeedView>,
    load: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEvent> for SoundPage {}

impl SoundPage {
    pub fn new(sound: Rc<SoundLink>, cx: &mut Context<Self>) -> Self {
        let feed = cx.new(|cx| FeedView::new(Kind::Wide, None, cx));
        let subscriptions = [
            cx.subscribe(&feed, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&feed, |this, _, event: &FeedEvent, cx| {
                if matches!(event, FeedEvent::Retry) {
                    this.load(cx);
                }
            }),
        ];
        let backend = cx.global::<Backend>().clone();
        let mut this = Self { backend, sound, feed, load: None, _subscriptions: subscriptions };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (youtube, token) = (self.backend.youtube.clone(), self.sound.token.clone());
        let found = self.backend.run(async move { youtube.more_feed(&token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(found) => this.feed.update(cx, |feed, cx| feed.set(in_a_grid(found), cx)),
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Error),
                            "the Shorts with a sound didn't load: {error:#}"
                        );
                        this.feed.update(cx, FeedView::fail);
                    }
                }
                cx.notify();
            });
        }));
    }
}

// All of them show, and not only the first few.
fn in_a_grid(mut found: Feed) -> Feed {
    for section in &mut found.sections {
        section.layout = Layout::Grid;
    }
    found
}

impl Render for SoundPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let leaver = cx.weak_entity();
        let bar = title_bar(self.sound.name.clone(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |_, cx| cx.emit(PageEvent::Leave));
        });
        let owner = self.sound.owner.clone().map(|owner| {
            div().px_3().pb_2().truncate().text_size(px(12.0)).text_color(theme.text_secondary).child(owner)
        });
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .children(owner)
            .child(div().flex_1().min_h_0().w_full().child(self.feed.clone()))
    }
}
