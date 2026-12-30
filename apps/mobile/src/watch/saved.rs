use ferristube_downloads::Saved;
use ferristube_ui::downloads::{label, page_of};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context};

use super::{Watch, WatchEvent};
use crate::downloads::DownloadList;
use crate::tools::Tools;

impl Watch {
    // Without YouTube, there's what was saved with the video.
    pub(super) fn load_saved(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.video.as_ref().and_then(|video| video.id.parse().ok()) else { return };
        let saved = DownloadList::of(cx).read(cx).downloads().saved(id);
        self.is_saved = true;
        self.load = Some(cx.spawn(async move |this, cx| {
            // The player says what is wrong with it.
            let Ok(saved) = saved.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                this.show_saved(&saved, cx);
            });
        }));
    }

    fn show_saved(&mut self, saved: &Saved, cx: &mut Context<Self>) {
        let mut page = page_of(saved);
        page.views.clone_from(&saved.info.views);
        page.exact_views.clone_from(&saved.info.exact_views);
        page.likes.clone_from(&saved.info.likes);
        if let Some(title) = saved.info.better_title.clone().filter(|_| cx.global::<Tools>().has_better_titles()) {
            page.title = title;
        }
        self.show(page, cx);
        cx.notify();
    }

    pub(super) fn is_downloaded(&self, cx: &App) -> bool {
        let list = DownloadList::of(cx).read(cx);
        self.video.as_ref().is_some_and(|video| list.known().is_downloaded(&video.id))
    }

    // Whether the button says something else now.
    pub(super) fn follow_download(&mut self, cx: &mut Context<Self>) {
        let list = DownloadList::of(cx).read(cx);
        let known = self.video.as_ref().map(|video| label(list.known().find(&video.id).map(AsRef::as_ref)));
        if known != self.download {
            self.download = known;
            cx.notify();
        }
    }

    // YouTube's own buttons have nothing to say about it.
    pub(super) fn render_saved_actions(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let online =
            super::actions::pill("watch-online", "Watch on YouTube", theme).on_click(cx.listener(|this, _, _, cx| {
                if let Some(video) = &this.video {
                    let mut video = video.clone();
                    std::rc::Rc::make_mut(&mut video).is_download = false;
                    cx.emit(WatchEvent::Open { video, start: 0.0 });
                }
            }));
        gpui::div().px_3().pt_1().pb_4().flex().gap_2().children(self.render_download(theme, cx)).child(online)
    }
}
