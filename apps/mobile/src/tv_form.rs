use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_cast::TvId;
use ferristube_ui::motion::Presence;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    App, Autocapitalize, Context, Entity, FontWeight, Global, Role, ScrollHandle, SharedString, Subscription,
    TextInputAction, TextInputConfiguration, WeakEntity, Window, div, px,
};

use crate::computers::{Computers, Linking, PlaySheet, show_tvs};
use crate::field::{SUBMITS, Submit, focus, menu_area};
use crate::letters::around;
use crate::notice::Notice;
use crate::press::Touchable;
use crate::soon::wide_button;
use crate::wide::{READ, margin};

// As the form for playlists, which is guessed too.
const OPEN: Duration = Duration::from_millis(200);
const CLOSE: Duration = Duration::from_millis(150);
const SHADE: f32 = 0.5;
const RISES: f32 = 60.0;
const SIDE: f32 = 16.0;
const FIELD: f32 = 48.0;
const RADIUS: f32 = 12.0;
const OFF: f32 = 0.4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    // By the code that the TV shows. The person came from a video, or else from the settings.
    Link { is_for_video: bool },
    Rename(TvId),
}

struct Open {
    purpose: Purpose,
    input: Entity<TextInput>,
    trouble: Option<SharedString>,
    _edits: Subscription,
}

// Links a TV by its code, or names one, right above the keyboard.
pub struct TvForm {
    computers: Entity<Computers>,
    open: Option<Open>,
    presence: Presence,
    scroll: ScrollHandle,
}

struct TheForm(WeakEntity<TvForm>);

impl Global for TheForm {}

impl TvForm {
    pub fn new(computers: Entity<Computers>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(TheForm(cx.weak_entity()));
        cx.observe_in(&computers, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let presence = Presence::hidden().lasting(OPEN, CLOSE);
        Self { computers, open: None, presence, scroll: ScrollHandle::new() }
    }

    pub fn link(is_for_video: bool, window: &mut Window, cx: &mut App) {
        Self::show(Purpose::Link { is_for_video }, SharedString::default(), window, cx);
    }

    pub fn rename(tv: TvId, name: SharedString, window: &mut Window, cx: &mut App) {
        Self::show(Purpose::Rename(tv), name, window, cx);
    }

    fn show(purpose: Purpose, text: SharedString, window: &mut Window, cx: &mut App) {
        let Some(TheForm(form)) = cx.try_global() else { return };
        let _ = form.clone().update(cx, |form, cx| form.begin(purpose, text, window, cx));
    }

    fn begin(&mut self, purpose: Purpose, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let keyboard = TextInputConfiguration {
            suggestions: false,
            autocorrect: false,
            autocapitalize: Autocapitalize::Words,
            input_action: TextInputAction::Done,
        };
        let placeholder = if matches!(purpose, Purpose::Link { .. }) { "TV code" } else { "Name" };
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx).with_keyboard(keyboard);
            input.set_text(text, cx);
            input
        });
        let edits = cx.subscribe(&input, |this, _, _: &Edited, cx| {
            if let Some(open) = &mut this.open {
                open.trouble = None;
            }
            cx.notify();
        });
        focus(&input, window, cx);
        self.scroll = ScrollHandle::new();
        self.open = Some(Open { purpose, input, trouble: None, _edits: edits });
        self.presence.set(true);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.presence.set(false);
            self.computers.update(cx, |computers, _| computers.tvs.linking = None);
            window.blur(cx);
            cx.notify();
        }
    }

    fn is_asking(&self, cx: &App) -> bool {
        matches!(self.computers.read(cx).tvs.linking, Some(Linking::Asking))
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|_| self.presence.is_shown()) else { return };
        let Purpose::Link { is_for_video } = open.purpose else { return };
        let computers = self.computers.read(cx);
        match &computers.tvs.linking {
            Some(Linking::Linked(tv)) => {
                let name = computers.tv_name(*tv);
                self.close(window, cx);
                Notice::tell(format!("{name} is linked"), cx);
                // Nothing goes there without another tap.
                if is_for_video {
                    PlaySheet::open(self.computers.clone(), false, cx);
                } else {
                    show_tvs(&self.computers, cx);
                }
            }
            Some(Linking::Failed(text)) => {
                open.trouble = Some(text.clone());
                self.computers.update(cx, |computers, _| computers.tvs.linking = None);
            }
            Some(Linking::Asking) | None => {}
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() || self.is_asking(cx) {
            return;
        }
        let Some(open) = &mut self.open else { return };
        let text = open.input.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        match open.purpose {
            Purpose::Link { .. } => {
                if !self.computers.update(cx, |computers, cx| computers.link_tv(&text, cx)) {
                    open.trouble = Some("The code only has digits, usually 12 of them.".into());
                }
            }
            Purpose::Rename(tv) => {
                self.computers.read(cx).rename_tv(tv, &text);
                self.close(window, cx);
            }
        }
        cx.notify();
    }
}

impl Render for TvForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let look = self.presence.look(cx);
        if look.is_none() {
            self.open = None;
        }
        let (Some(look), Some(open)) = (look, &self.open) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>().clone();
        let safe = window.insets().safe_area;
        let below = window.keyboard().bottom.max(safe.bottom);
        let side = margin(READ, window);
        let is_asking = self.is_asking(cx);
        let can_submit = !is_asking && !open.input.read(cx).text().trim().is_empty();
        let (heading, words, verb) = match open.purpose {
            Purpose::Link { .. } => (
                "Link a TV",
                Some("Open YouTube on the TV. In its settings, choose \"Link with TV code\" and type that code here."),
                if is_asking { "Linking..." } else { "Link" },
            ),
            Purpose::Rename(_) => ("Rename the TV", None, "Save"),
        };
        let small = |text: SharedString| {
            div().px(px(SIDE)).text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary).child(text)
        };
        let field = div()
            .id("tv-field")
            .key_context(SUBMITS)
            .on_action(cx.listener(|this, _: &Submit, window, cx| this.submit(window, cx)))
            .mx(px(SIDE))
            .h(px(around(FIELD, 16.0)))
            .px_3()
            .rounded(px(8.0))
            .bg(theme.chip)
            .text_size(px(16.0))
            .child(div().relative().size_full().child(open.input.clone()).child(menu_area(open.input.clone())));
        let submit = wide_button("submit-tv", verb, &theme)
            .when(!can_submit, |button| button.opacity(OFF))
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let cancel = wide_button("cancel-tv", word(Word::Cancel, cx), &theme)
            .bg(theme.menu)
            .text_color(theme.text)
            .lights_up(&theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let heading = div().px(px(SIDE)).pt_4().pb_3().text_size(px(18.0)).font_weight(FontWeight::BOLD).child(heading);
        let body = div()
            .id("tv-form")
            .w_full()
            .max_h(window.viewport_size().height - safe.top - below)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .child(heading)
            .children(words.map(|words| small(words.into()).pb_3()))
            .child(field)
            .children(open.trouble.clone().map(|text| small(text).pt_2().text_color(theme.text)))
            .child(div().p(px(SIDE)).flex().justify_end().gap_2().child(cancel).child(submit));
        page.child(
            div()
                .id("tv-shade")
                .role(Role::Button)
                .aria_label(word(Word::Close, cx))
                .absolute()
                .inset_0()
                .occlude()
                .bg(black(SHADE * look.value))
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .bottom(below - px(RISES * (1.0 - look.value)))
                .opacity(look.value)
                .occlude()
                .overflow_hidden()
                .rounded_t(px(RADIUS))
                .pl(safe.left + side)
                .pr(safe.right + side)
                .bg(theme.menu)
                .child(body),
        )
        // What is below it, as the system's bar or the keyboard while it comes up.
        .child(div().absolute().left_0().bottom_0().w_full().h(below).occlude().bg(theme.menu).opacity(look.value))
    }
}
