use std::rc::Rc;

use ferristube_account::Identity;
use ferristube_innertube::{DismissalKind, EditFailure, FeedbackToken, Reasons};
use gpui::{Context, SharedString};

use crate::card_state::{CardDeed, CardState, Gone, Turn};
use crate::library::on_library_change;
use crate::queue::Spot;
use crate::root::Root;

const WATCH_LATER: &str = "WL";

impl Root {
    pub fn act_on_card(&mut self, card: &Rc<CardState>, deed: CardDeed, cx: &mut Context<Self>) {
        match deed {
            CardDeed::Dismiss(kind) => self.dismiss(card, kind, cx),
            CardDeed::Undo => self.undo_dismissal(card, cx),
            CardDeed::AskWhy => {
                if let Some(reasons) = card.gone().and_then(|gone| gone.reasons.clone()) {
                    self.why.update(cx, |why, cx| why.open(card.clone(), reasons, cx));
                }
            }
            CardDeed::SendReasons(chosen) => self.send_reasons(card, &chosen, cx),
            CardDeed::Save(is_saved) => self.save_card(card, is_saved, cx),
            CardDeed::Queue => {
                let Some(video) = card.video.clone() else { return };
                let id = video.video_id.clone();
                self.add_to_queue(video, Spot::End, cx);
                card.is_queued.set(self.queue().read(cx).has(&id));
            }
        }
        // The card can be in a view that keeps its last picture.
        cx.refresh_windows();
    }

    fn dismiss(&mut self, card: &Rc<CardState>, kind: DismissalKind, cx: &mut Context<Self>) {
        let Some(dismissal) = card.dismissal(kind) else { return };
        let Some(who) = self.identity() else {
            self.show_notice("Sign in to tell YouTube what you don't want to see.".into(), cx);
            return;
        };
        let gone = Rc::new(Gone {
            kind,
            who: who.clone(),
            text: dismissal.done.clone().map_or_else(|| "Video removed".into(), Into::into),
            undo: dismissal.undo.as_ref().map(|undo| undo.label.clone().into()),
            why: dismissal.reasons.as_ref().map(|reasons| reasons.label.clone().into()),
            reasons: dismissal.reasons.clone().map(Rc::new),
            is_sent: Rc::default(),
        });
        card.set_gone(Some(gone.clone()));
        let tokens = vec![dismissal.token.clone()];
        self.send_feedback(card, who, tokens, cx, move |this, card, result, cx| match result {
            Ok(late) => {
                gone.is_sent.set(true);
                if let Some(late) = late.filter(|_| gone.reasons.is_none() && is_same(card, &gone)) {
                    card.set_gone(Some(Rc::new(gone.with_reasons(late))));
                }
            }
            Err(failure) => {
                if is_same(card, &gone) {
                    card.set_gone(None);
                }
                this.show_notice(
                    match failure {
                        EditFailure::Refused(_) => "YouTube didn't take that, so nothing was removed. Try again.",
                        EditFailure::Unclear(_) => {
                            "YouTube didn't answer, so it's unclear whether it will stop suggesting this."
                        }
                    }
                    .into(),
                    cx,
                );
            }
        });
    }

    fn undo_dismissal(&mut self, card: &Rc<CardState>, cx: &mut Context<Self>) {
        let Some(gone) = card.gone() else { return };
        let undo = card.dismissal(gone.kind).and_then(|dismissal| dismissal.undo.as_ref());
        let Some(token) = undo.map(|undo| undo.token.clone()) else { return };
        card.set_gone(None);
        let (who, is_sent) = (gone.who.clone(), gone.is_sent.clone());
        let mut turn = card.take_turn();
        let (card, backend) = (card.clone(), self.backend().clone());
        cx.spawn(async move |this, cx| {
            turn.start().await;
            // The removal didn't go through, so there is nothing to take back.
            if !is_sent.get() {
                return;
            }
            let youtube = backend.youtube.clone();
            let sent = backend.run(async move { Ok(youtube.send_feedback(&who, &[token]).await) }).await;
            let Err(failure) = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error))) else { return };
            log::warn!("a removed card didn't come back: {failure}");
            let _ = this.update(cx, |this, cx| {
                if !card.is_gone() {
                    card.set_gone(Some(gone));
                }
                let notice = match failure {
                    EditFailure::Refused(_) => "YouTube didn't undo that. Try again.",
                    EditFailure::Unclear(_) => "YouTube didn't answer, so it's unclear whether that was undone.",
                };
                this.show_notice(notice.into(), cx);
                cx.refresh_windows();
            });
        })
        .detach();
    }

    fn send_reasons(&mut self, card: &Rc<CardState>, chosen: &[usize], cx: &mut Context<Self>) {
        let Some(gone) = card.gone() else { return };
        let Some(reasons) = gone.reasons.clone() else { return };
        let tokens: Vec<_> =
            chosen.iter().filter_map(|&index| reasons.options.get(index)).map(|reason| reason.token.clone()).collect();
        if tokens.is_empty() {
            return;
        }
        let text = reasons.done.clone().map_or_else(|| "Thanks for telling us".into(), SharedString::from);
        let answered = Rc::new(gone.answered(text));
        card.set_gone(Some(answered.clone()));
        self.send_feedback(card, gone.who.clone(), tokens, cx, move |this, card, result, cx| {
            let Err(failure) = result else { return };
            if is_same(card, &answered) {
                card.set_gone(Some(gone));
            }
            let notice = match failure {
                EditFailure::Refused(_) => "Your answer wasn't sent. Try again.",
                EditFailure::Unclear(_) => "YouTube didn't answer, so it's unclear whether it got your reasons.",
            };
            this.show_notice(notice.into(), cx);
        });
    }

    fn send_feedback(
        &self,
        card: &Rc<CardState>,
        who: Identity,
        tokens: Vec<FeedbackToken>,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, &Rc<CardState>, Result<Option<Reasons>, EditFailure>, &mut Context<Self>) + 'static,
    ) {
        let mut turn = card.take_turn();
        let (card, backend) = (card.clone(), self.backend().clone());
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent = backend.run(async move { Ok(youtube.send_feedback(&who, &tokens).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            if let Err(failure) = &result {
                log::warn!("YouTube didn't hear what isn't wanted: {failure}");
            }
            let _ = this.update(cx, |this, cx| {
                then(this, &card, result, cx);
                cx.refresh_windows();
            });
        })
        .detach();
    }

    fn save_card(&mut self, card: &Rc<CardState>, is_saved: bool, cx: &mut Context<Self>) {
        let Some(video_id) = card.video.as_ref().map(|video| video.video_id.clone()) else { return };
        if self.identity().is_some() {
            card.is_saved.set(is_saved);
        }
        let (turn, card) = (card.take_turn(), card.clone());
        self.save_for_later(video_id, is_saved, turn, cx, move |_, is_done, cx| {
            if !is_done {
                card.is_saved.set(!is_saved);
                cx.refresh_windows();
            }
        });
    }

    // Says itself what went wrong. `then` hears whether it worked.
    pub fn save_for_later(
        &mut self,
        video_id: SharedString,
        is_saved: bool,
        mut turn: Turn,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        let Some(who) = self.identity() else {
            self.show_notice("Sign in to save videos to Watch later.".into(), cx);
            return;
        };
        let backend = self.backend().clone();
        cx.spawn(async move |this, cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent =
                backend.run(async move { Ok(youtube.set_saved(&who, WATCH_LATER, &video_id, is_saved).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                on_library_change(cx);
                then(this, result.is_ok(), cx);
                let Err(failure) = result else { return };
                log::warn!("Watch later wasn't changed: {failure}");
                let notice = match (failure, is_saved) {
                    (EditFailure::Refused(_), true) => "The video wasn't saved to Watch later. Try again.",
                    (EditFailure::Refused(_), false) => "The video wasn't removed from Watch later. Try again.",
                    (EditFailure::Unclear(_), true) => {
                        "YouTube didn't answer, so it's unclear whether the video was saved to Watch later."
                    }
                    (EditFailure::Unclear(_), false) => {
                        "YouTube didn't answer, so it's unclear whether the video was removed from Watch later."
                    }
                };
                this.show_notice(notice.into(), cx);
            });
        })
        .detach();
    }
}

fn is_same(card: &CardState, gone: &Rc<Gone>) -> bool {
    card.gone().is_some_and(|now| Rc::ptr_eq(&now, gone))
}

impl Gone {
    fn with_reasons(&self, reasons: Reasons) -> Self {
        Self {
            why: Some(reasons.label.clone().into()),
            reasons: Some(Rc::new(reasons)),
            text: self.text.clone(),
            undo: self.undo.clone(),
            who: self.who.clone(),
            is_sent: self.is_sent.clone(),
            kind: self.kind,
        }
    }

    fn answered(&self, text: SharedString) -> Self {
        Self {
            text,
            why: None,
            reasons: None,
            undo: self.undo.clone(),
            who: self.who.clone(),
            is_sent: self.is_sent.clone(),
            kind: self.kind,
        }
    }
}
