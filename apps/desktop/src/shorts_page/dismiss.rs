use ferristube_innertube::{DismissalKind, EditFailure};
use gpui::{Context, SharedString};

use super::short_view::{ShortEvent, ShortView};
use crate::browser::open_in_browser;
use crate::navigation::PageEvent;

impl ShortView {
    // The page moves on to the next Short once YouTube knows.
    pub(super) fn dismiss(&mut self, kind: DismissalKind, cx: &mut Context<Self>) {
        let dismissals = self.about.iter().flat_map(|about| &about.dismissals);
        let Some(dismissal) = dismissals.into_iter().find(|dismissal| dismissal.kind == kind).cloned() else { return };
        let Some(who) = self.backend.youtube.account().identity() else {
            self.tell("Sign in to tell YouTube what you don't want to see.", cx);
            return;
        };
        let (youtube, token) = (self.backend.youtube.clone(), dismissal.token);
        let sent = self.backend.run(async move { Ok(youtube.send_feedback(&who, &[token]).await) });
        let done = dismissal.done.map_or_else(|| "Video removed".into(), SharedString::from);
        cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| match result {
                Ok(_) => {
                    cx.emit(ShortEvent::Page(PageEvent::Notice(done)));
                    cx.emit(ShortEvent::Dismissed);
                }
                Err(failure) => {
                    log::warn!("a Short wasn't removed: {failure}");
                    let notice = match failure {
                        EditFailure::Refused(_) => "YouTube didn't take that. Try again.",
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether it will stop suggesting this."
                        }
                    };
                    this.tell(notice, cx);
                }
            });
        })
        .detach();
    }

    // The website asks for the reason.
    pub(super) fn report(&mut self, cx: &mut Context<Self>) {
        self.set_playing(false, cx);
        open_in_browser(&self.page_url(), cx);
    }
}
