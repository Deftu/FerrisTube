use std::rc::Rc;

use ferristube_account::Identity;
use ferristube_innertube::{CommentAnswer, EditFailure, LikeStatus, ReportForm};
use gpui::{Context, SharedString};

use crate::post_card::{PostCard, PostDeed};
use crate::root::Root;

impl Root {
    pub fn act_on_post(&mut self, post: &Rc<PostCard>, deed: PostDeed, cx: &mut Context<Self>) {
        if matches!(deed, PostDeed::Translate) {
            return self.translate_post(post, cx);
        }
        let Some(who) = self.identity() else {
            let is_vote = matches!(deed, PostDeed::Vote(_));
            let notice = if is_vote { "Sign in to vote." } else { "Sign in to rate posts." };
            return self.show_notice(notice.into(), cx);
        };
        if post.is_busy.get() {
            return;
        }
        match deed {
            PostDeed::Rate(wanted) => self.rate_post(post, who, wanted, cx),
            PostDeed::Vote(index) => self.vote(post, who, index, cx),
            PostDeed::Translate => {}
        }
        // The post can be in a view that keeps its last picture.
        cx.refresh_windows();
    }

    fn translate_post(&mut self, post: &Rc<PostCard>, cx: &mut Context<Self>) {
        let offer = post.translation.as_ref().and_then(|translation| translation.borrow_mut().toggle());
        cx.refresh_windows();
        let Some(offer) = offer else { return };
        let (post, youtube) = (post.clone(), self.backend().youtube.clone());
        let text = self.backend().run(async move { youtube.translate(&offer).await });
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let is_there = post.translation.as_ref().is_some_and(|it| it.borrow_mut().receive(text));
            let _ = this.update(cx, |this, cx| {
                if !is_there {
                    this.show_notice("The post wasn't translated. Try again.".into(), cx);
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }

    fn rate_post(&mut self, post: &Rc<PostCard>, who: Identity, wanted: LikeStatus, cx: &mut Context<Self>) {
        let before = post.rating.get();
        let is_undone = before == wanted;
        let action = match (wanted, is_undone) {
            (LikeStatus::Liked, false) => &post.actions.like,
            (LikeStatus::Liked, true) => &post.actions.unlike,
            (_, false) => &post.actions.dislike,
            (_, true) => &post.actions.undislike,
        };
        let Some(action) = action.clone() else {
            return self.show_notice("YouTube doesn't let you rate this post.".into(), cx);
        };
        post.rating.set(if is_undone { LikeStatus::None } else { wanted });
        if post.rating.get() == LikeStatus::Liked {
            post.pop.borrow_mut().start();
        }
        self.send_deed(post, who, action, "Your rating wasn't saved. Try again.", cx, move |post| {
            post.rating.set(before)
        });
    }

    fn vote(&mut self, post: &Rc<PostCard>, who: Identity, index: usize, cx: &mut Context<Self>) {
        let Some(poll) = post.poll.as_ref().map(|poll| &poll.ballot).filter(|poll| !poll.is_settled()) else { return };
        let before = poll.chosen.get();
        let Some((action, chosen)) = poll.vote(index) else {
            return self.show_notice("YouTube doesn't take votes here.".into(), cx);
        };
        poll.chosen.set(chosen);
        self.send_deed(post, who, action, "Your vote wasn't saved. Try again.", cx, move |post| {
            if let Some(poll) = &post.poll {
                poll.ballot.chosen.set(before);
            }
        });
    }

    // What was done shows at once, and `undo` takes it back if YouTube refuses it.
    fn send_deed(
        &self,
        post: &Rc<PostCard>,
        who: Identity,
        action: String,
        failed: &'static str,
        cx: &Context<Self>,
        undo: impl FnOnce(&PostCard) + 'static,
    ) {
        post.is_busy.set(true);
        let (post, youtube) = (post.clone(), self.backend().youtube.clone());
        let sent = self.backend().run(async move { Ok(youtube.act_on_comment(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            post.is_busy.set(false);
            let notice = match answer {
                Ok(CommentAnswer::Done(())) => None,
                Ok(CommentAnswer::Refused(reason)) => Some(reason.map_or(failed.into(), SharedString::from)),
                Err(failure) => {
                    log::warn!("a post wasn't changed: {failure}");
                    Some(match failure {
                        EditFailure::Refused(_) => failed.into(),
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether that was saved.".into()
                        }
                    })
                }
            };
            if notice.is_some() {
                undo(&post);
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(notice) = notice {
                    this.show_notice(notice, cx);
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }

    pub fn report(&mut self, form: ReportForm, cx: &mut Context<Self>) {
        match self.identity() {
            Some(who) => self.report.update(cx, |dialog, cx| dialog.open(who, form, cx)),
            None => self.show_notice("Sign in to report this.".into(), cx),
        }
    }
}
