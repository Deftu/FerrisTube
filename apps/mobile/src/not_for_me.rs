use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ferristube_account::Identity;
use ferristube_backend::{Backend, Turns};
use ferristube_innertube::{Dismissal, DismissalKind, EditFailure, FeedbackToken, Reasons};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Role, SharedString, Stateful, Window, div, px};

use crate::letters::{Grows, are_large, around, grown};
use crate::notice::Notice;
use crate::press::Touchable;
use crate::sheet::{Entry, Menu, Sheet};
use crate::video::Video;

// Guessed.
const BUTTON: f32 = 40.0;
const HEIGHT: f32 = 112.0;
const SIDE: f32 = 12.0;
const BELOW: f32 = 24.0;

// For the list, which has to draw itself again and measure the card anew.
pub type OnChange = Rc<dyn Fn(&mut App)>;

// What a card's menu offers against more like it, and what became of that. All copies of a video share it.
#[derive(Default)]
pub struct Unwanted {
    offers: Vec<Dismissal>,
    gone: RefCell<Option<Rc<Gone>>>,
    turns: Turns,
}

// Takes the card's place once the person doesn't want it.
struct Gone {
    // Only this account can take it back.
    who: Identity,
    text: SharedString,
    undo: Option<(SharedString, FeedbackToken)>,
    reasons: Option<Rc<Reasons>>,
    // Whether YouTube has it, or may have it.
    is_sent: Rc<Cell<bool>>,
}

impl Gone {
    fn answered(&self, text: SharedString, reasons: Option<Rc<Reasons>>) -> Rc<Self> {
        let (who, undo, is_sent) = (self.who.clone(), self.undo.clone(), self.is_sent.clone());
        Rc::new(Self { who, text, undo, reasons, is_sent })
    }
}

impl Unwanted {
    pub fn new(offers: Vec<Dismissal>) -> Option<Rc<Self>> {
        (!offers.is_empty()).then(|| Rc::new(Self { offers, ..Self::default() }))
    }

    pub fn is_gone(&self) -> bool {
        self.gone.borrow().is_some()
    }

    fn is(&self, gone: &Rc<Gone>) -> bool {
        self.gone.borrow().as_ref().is_some_and(|now| Rc::ptr_eq(now, gone))
    }

    fn set(&self, gone: Option<Rc<Gone>>, on_change: &OnChange, cx: &mut App) {
        self.gone.replace(gone);
        on_change(cx);
    }

    fn dismiss(self: &Rc<Self>, offer: &Dismissal, on_change: OnChange, cx: &mut App) {
        let Some(who) = cx.global::<Backend>().youtube.account().identity().filter(|_| !self.is_gone()) else { return };
        let gone = Rc::new(Gone {
            who: who.clone(),
            text: offer.done.clone().map_or_else(|| "Video removed".into(), Into::into),
            undo: offer.undo.as_ref().map(|undo| (undo.label.clone().into(), undo.token.clone())),
            reasons: offer.reasons.clone().map(Rc::new),
            is_sent: Rc::default(),
        });
        self.set(Some(gone.clone()), &on_change, cx);
        let this = self.clone();
        self.send(who, offer.token.clone(), cx, move |result, cx| match result {
            Ok(late) => {
                gone.is_sent.set(true);
                // YouTube can ask for the reason only now.
                if let Some(late) = late.filter(|_| gone.reasons.is_none() && this.is(&gone)) {
                    let asked = gone.answered(gone.text.clone(), Some(Rc::new(late)));
                    this.set(Some(asked), &on_change, cx);
                }
            }
            Err(failure) => {
                // Taking back what YouTube doesn't have does no harm.
                gone.is_sent.set(matches!(failure, EditFailure::Unclear(_)));
                // The person has taken it back already.
                if !this.is(&gone) {
                    return;
                }
                this.set(None, &on_change, cx);
                Notice::tell(
                    match failure {
                        EditFailure::Refused(_) => "YouTube didn't take that. Try again.",
                        EditFailure::Unclear(_) => "YouTube didn't answer, so it may still suggest this.",
                    },
                    cx,
                );
            }
        });
    }

    fn undo(self: &Rc<Self>, on_change: OnChange, cx: &mut App) {
        let Some(gone) = self.gone.borrow().clone() else { return };
        let Some((_, token)) = gone.undo.clone() else { return };
        self.set(None, &on_change, cx);
        let (this, backend, mut turn) = (self.clone(), cx.global::<Backend>().clone(), self.turns.take());
        cx.spawn(async move |cx| {
            turn.start().await;
            // YouTube refused it, so there is nothing to take back.
            if !gone.is_sent.get() {
                return;
            }
            let (youtube, who) = (backend.youtube.clone(), gone.who.clone());
            let sent = backend.run(async move { Ok(youtube.send_feedback(&who, &[token]).await) }).await;
            let Err(failure) = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error))) else { return };
            log::warn!("a removed card didn't come back: {failure}");
            cx.update(|cx| {
                if !this.is_gone() {
                    this.set(Some(gone), &on_change, cx);
                }
                Notice::tell(
                    match failure {
                        EditFailure::Refused(_) => "That couldn't be undone. Try again.",
                        EditFailure::Unclear(_) => "YouTube didn't answer, so it's unclear whether that was undone.",
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    fn ask_why(self: &Rc<Self>, on_change: &OnChange, cx: &mut App) {
        let Some(gone) = self.gone.borrow().clone() else { return };
        let Some(reasons) = gone.reasons.clone() else { return };
        let entries = reasons.options.iter().map(|reason| {
            let (this, gone, reasons) = (self.clone(), gone.clone(), reasons.clone());
            let (token, on_change) = (reason.token.clone(), on_change.clone());
            let act = move |_: &mut Window, cx: &mut App| {
                this.send_reason(&gone, &reasons, token.clone(), on_change.clone(), cx);
            };
            Entry::choice(reason.label.clone(), false, Rc::new(act))
        });
        let entries = entries.collect();
        Sheet::ask(Menu { title: Some(reasons.title.clone().into()), entries, ..Menu::default() }, cx);
    }

    fn send_reason(
        self: &Rc<Self>,
        gone: &Rc<Gone>,
        reasons: &Reasons,
        token: FeedbackToken,
        on_change: OnChange,
        cx: &mut App,
    ) {
        if !self.is(gone) {
            return;
        }
        let text = reasons.done.clone().map_or_else(|| "Thanks for telling us".into(), Into::into);
        let answered = gone.answered(text, None);
        self.set(Some(answered.clone()), &on_change, cx);
        let (this, gone) = (self.clone(), gone.clone());
        self.send(gone.who.clone(), token, cx, move |result, cx| {
            let Err(failure) = result else { return };
            if this.is(&answered) {
                this.set(Some(gone), &on_change, cx);
            }
            Notice::tell(
                match failure {
                    EditFailure::Refused(_) => "Your answer wasn't sent. Try again.",
                    EditFailure::Unclear(_) => "YouTube didn't answer, so it's unclear whether it got your answer.",
                },
                cx,
            );
        });
    }

    fn send(
        &self,
        who: Identity,
        token: FeedbackToken,
        cx: &App,
        then: impl FnOnce(Result<Option<Reasons>, EditFailure>, &mut App) + 'static,
    ) {
        let (backend, mut turn) = (cx.global::<Backend>().clone(), self.turns.take());
        cx.spawn(async move |cx| {
            turn.start().await;
            let youtube = backend.youtube.clone();
            let sent = backend.run(async move { Ok(youtube.send_feedback(&who, &[token]).await) }).await;
            let result = sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            if let Err(failure) = &result {
                log::warn!("YouTube didn't hear what isn't wanted: {failure}");
            }
            cx.update(|cx| then(result, cx));
        })
        .detach();
    }
}

// For the menu of a video. YouTube only offers them to whoever is signed in.
pub fn entries(video: &Video, on_change: &OnChange, cx: &App) -> Vec<Entry> {
    let is_signed_in = cx.global::<Backend>().youtube.account().is_signed_in();
    let Some(unwanted) = video.unwanted.as_ref().filter(|_| is_signed_in) else { return Vec::new() };
    let entry = |offer: &Dismissal| {
        let icon = match offer.kind {
            DismissalKind::Video => Icon::NotInterested,
            DismissalKind::Channel => Icon::DontRecommend,
        };
        let (label, unwanted, offer) = (offer.label.clone(), unwanted.clone(), offer.clone());
        let on_change = on_change.clone();
        Entry::new(icon, label, Rc::new(move |_, cx| unwanted.dismiss(&offer, on_change.clone(), cx)))
    };
    unwanted.offers.iter().map(entry).collect()
}

// What stands where the card was, or nothing if the card is still there.
pub fn gone_card(
    index: usize,
    video: &Video,
    on_change: impl Fn() -> OnChange,
    theme: &Theme,
) -> Option<Stateful<Div>> {
    let unwanted = video.unwanted.as_ref()?;
    let gone = unwanted.gone.borrow().clone()?;
    let undo = gone.undo.as_ref().map(|(label, _)| {
        let (unwanted, on_change) = (unwanted.clone(), on_change());
        button("undo-dismissal", label.clone(), theme).on_click(move |_, _, cx| unwanted.undo(on_change.clone(), cx))
    });
    let why = gone.reasons.as_ref().map(|reasons| {
        let (unwanted, on_change) = (unwanted.clone(), on_change());
        let label = SharedString::from(reasons.label.clone());
        button("tell-why", label, theme).on_click(move |_, _, cx| unwanted.ask_why(&on_change, cx))
    });
    let card = div()
        .size_full()
        .px_4()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded(px(SIDE))
        .bg(theme.chip)
        .text_size(px(14.0))
        .line_height(px(20.0))
        .child(div().w_full().text_center().line_clamp(2).child(gone.text.clone()))
        .child(div().flex().when(are_large(), |row| row.flex_wrap().justify_center()).children(undo).children(why));
    Some(div().id(("gone", index)).w_full().h(px(gone_height())).px(px(SIDE)).pb(px(BELOW)).child(card))
}

fn gone_height() -> f32 {
    // With large letters, its two buttons don't fit beside each other.
    let below = if are_large() { around(BUTTON, 14.0) } else { 0.0 };
    grown(HEIGHT + BELOW, &[(14.0, 20.0), (14.0, 20.0)]) + below
}

fn button(id: &'static str, label: SharedString, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tall(BUTTON)
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .text_color(theme.link)
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
        .child(label)
}
