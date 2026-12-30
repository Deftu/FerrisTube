use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use ferristube_account::Identity;
use ferristube_innertube::{Dismissal, DismissalKind, Reasons};
use futures::channel::oneshot::{Receiver, Sender, channel};
use gpui::prelude::*;
use gpui::{App, Context, Div, EventEmitter, FocusHandle, FontWeight, SharedString, div, px};

use crate::context_menu::Action;
use crate::form::focusable;
use crate::navigation::PageEvent;
use crate::queue::Queued;
use crate::theme::Theme;

// What a card has beyond what it draws. Its menu and the buttons on its picture share it.
#[derive(Default)]
pub struct CardState {
    // Nothing for a playlist or a Short, which have no buttons on their picture.
    pub video: Option<Queued>,
    pub can_play: bool,
    pub dismissals: Vec<Dismissal>,
    // How far YouTube's red line goes, in seconds.
    pub left_at: Option<f64>,
    pub is_hovered: Cell<bool>,
    pub is_saved: Cell<bool>,
    pub is_queued: Cell<bool>,
    gone: RefCell<Option<Rc<Gone>>>,
    focus: OnceCell<FocusHandle>,
    turns: Turns,
}

// Takes the card's place once the person doesn't want it.
pub struct Gone {
    pub kind: DismissalKind,
    // Only this account can take it back.
    pub who: Identity,
    pub text: SharedString,
    // Labels of the buttons, or nothing where YouTube has none.
    pub undo: Option<SharedString>,
    pub why: Option<SharedString>,
    pub reasons: Option<Rc<Reasons>>,
    // Whether YouTube knows.
    pub is_sent: Rc<Cell<bool>>,
}

#[derive(Clone)]
pub enum CardDeed {
    Dismiss(DismissalKind),
    Undo,
    AskWhy,
    // By their place in the list.
    SendReasons(Rc<[usize]>),
    Save(bool),
    Queue,
}

impl CardState {
    pub fn new(video: Option<Queued>, can_play: bool, dismissals: Vec<Dismissal>) -> Self {
        Self { can_play: can_play && video.is_some(), video, dismissals, ..Self::default() }
    }

    pub fn dismissal(&self, kind: DismissalKind) -> Option<&Dismissal> {
        self.dismissals.iter().find(|dismissal| dismissal.kind == kind)
    }

    pub fn is_gone(&self) -> bool {
        self.gone.borrow().is_some()
    }

    pub fn gone(&self) -> Option<Rc<Gone>> {
        self.gone.borrow().clone()
    }

    pub fn set_gone(&self, gone: Option<Rc<Gone>>) {
        self.gone.replace(gone);
    }

    pub fn focus(&self, cx: &App) -> &FocusHandle {
        self.focus.get_or_init(|| cx.focus_handle().tab_index(0).tab_stop(true))
    }

    pub fn has_focus(&self, focus: &FocusHandle) -> bool {
        self.focus.get() == Some(focus)
    }

    pub fn take_turn(&self) -> Turn {
        self.turns.take()
    }
}

// Lets changes go out one after the other, so that the last click counts.
#[derive(Default)]
pub struct Turns(Cell<Option<Receiver<()>>>);

// The next one starts when this is dropped.
pub struct Turn {
    before: Option<Receiver<()>>,
    _after: Sender<()>,
}

impl Turns {
    pub fn take(&self) -> Turn {
        let (after, next) = channel();
        Turn { before: self.0.replace(Some(next)), _after: after }
    }
}

impl Turn {
    pub async fn start(&mut self) {
        if let Some(before) = self.before.take() {
            let _ = before.await;
        }
    }
}

// Something of the person's that YouTube keeps and that a click changes, like a rating. The changes go out one
// after the other. A copy stands for the same clicks.
pub struct Clicks<T>(Rc<Sent<T>>);

struct Sent<T> {
    // What YouTube has said last, for when it refuses what is shown.
    known: Cell<T>,
    // What it was before the changes that are on their way.
    before: Cell<T>,
    pending: Cell<usize>,
    turns: Turns,
}

pub struct Settled<T> {
    pub value: T,
    pub has_changed: bool,
}

impl<T> Clone for Clicks<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Copy + PartialEq> Clicks<T> {
    pub fn new(known: T) -> Self {
        let (known, before) = (Cell::new(known), Cell::new(known));
        Self(Rc::new(Sent { known, before, pending: Cell::default(), turns: Turns::default() }))
    }

    pub fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub fn is_waiting(&self) -> bool {
        self.0.pending.get() > 0
    }

    // Has to be followed by `settle`.
    pub fn take_turn(&self) -> Turn {
        let sent = &self.0;
        if !self.is_waiting() {
            sent.before.set(sent.known.get());
        }
        sent.pending.set(sent.pending.get() + 1);
        sent.turns.take()
    }

    // `accepted` is what YouTube has now, or nothing if it refused the change. Returns what to show once no
    // later change is on its way.
    pub fn settle(&self, accepted: Option<T>) -> Option<Settled<T>> {
        let sent = &self.0;
        if let Some(value) = accepted {
            sent.known.set(value);
        }
        sent.pending.set(sent.pending.get() - 1);
        let value = sent.known.get();
        (!self.is_waiting()).then(|| Settled { value, has_changed: value != sent.before.get() })
    }

    // YouTube said it somewhere else.
    pub fn learn(&self, value: T) {
        self.0.known.set(value);
    }
}

// What stands where the card was. It has no size of its own.
pub fn gone_card<T: EventEmitter<PageEvent>>(card: &Rc<CardState>, gone: &Gone, theme: &Theme, cx: &Context<T>) -> Div {
    let button = |id: &'static str, label: &SharedString, deed: CardDeed| {
        let (card, hover) = (card.clone(), theme.link.opacity(0.15));
        focusable(id, theme)
            .h(px(36.0))
            .px_3()
            .flex()
            .items_center()
            .rounded_full()
            .text_color(theme.link)
            .font_weight(FontWeight::MEDIUM)
            .hover(move |style| style.bg(hover))
            .child(label.clone())
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Act(Action::Card(card.clone(), deed.clone())));
            }))
    };
    // The focus stays when the card changes into this, and back.
    let undo = gone.undo.as_ref();
    let undo = undo.map(|label| button("undo-dismissal", label, CardDeed::Undo).track_focus(card.focus(cx)));
    let why = gone.why.as_ref().map(|label| button("tell-why", label, CardDeed::AskWhy));
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .p_2()
        .overflow_hidden()
        .rounded(px(12.0))
        .bg(theme.chip)
        .text_size(px(14.0))
        .line_height(px(20.0))
        .text_color(theme.text)
        .child(div().max_w_full().text_center().line_clamp(3).child(gone.text.clone()))
        .child(div().flex().flex_wrap().justify_center().children(undo).children(why))
}
