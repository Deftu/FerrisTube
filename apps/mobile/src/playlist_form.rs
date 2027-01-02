use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Backend, Word, word};
use ferristube_innertube::{DetailsChange, EditFailure, Privacy};
use ferristube_text::{self as text, Text};
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::privacy_words;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    App, Autocapitalize, Context, Div, Entity, FontWeight, Global, Role, ScrollHandle, SharedString, Stateful,
    Subscription, TextInputAction, TextInputConfiguration, WeakEntity, Window, div, px,
};

use crate::field::{SUBMITS, Submit, focus, menu_area};
use crate::letters::{Grows, around};
use crate::notice::Notice;
use crate::own_playlists::OwnPlaylists;
use crate::press::Touchable;
use crate::wide::{READ, margin};

// All guessed.
const OPEN: Duration = Duration::from_millis(200);
const CLOSE: Duration = Duration::from_millis(150);
const SHADE: f32 = 0.5;
const RISES: f32 = 60.0;
const SIDE: f32 = 16.0;
const FIELD: f32 = 48.0;
const CHOICE: f32 = 52.0;
const BUTTON: f32 = 40.0;
const RADIUS: f32 = 12.0;
const LONGEST: usize = 150;
const CHOICES: [Privacy; 3] = [Privacy::Public, Privacy::Unlisted, Privacy::Private];

type OnChange = Rc<dyn Fn(DetailsChange, &mut App)>;

// Asks for a playlist's name and who can see it, right above the keyboard.
pub struct PlaylistForm {
    backend: Backend,
    open: Option<Open>,
    presence: Presence,
    scroll: ScrollHandle,
}

struct Open {
    purpose: Purpose,
    input: Entity<TextInput>,
    // Nothing if YouTube didn't say who can see it now.
    privacy: Option<Privacy>,
    is_sending: bool,
    trouble: Option<Text>,
    _edits: Subscription,
}

enum Purpose {
    // With these videos in it.
    Create(Vec<String>),
    Edit { title: SharedString, privacy: Option<Privacy>, on_change: OnChange },
}

struct TheForm(WeakEntity<PlaylistForm>);

impl Global for TheForm {}

// From wherever in the app somebody wants a new one.
pub fn create_playlist(videos: Vec<String>, window: &mut Window, cx: &mut App) {
    show(Purpose::Create(videos), SharedString::default(), Some(Privacy::default()), window, cx);
}

pub fn edit_playlist(
    title: SharedString,
    privacy: Option<Privacy>,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) {
    show(Purpose::Edit { title: title.clone(), privacy, on_change }, title, privacy, window, cx);
}

fn show(purpose: Purpose, title: SharedString, privacy: Option<Privacy>, window: &mut Window, cx: &mut App) {
    let Some(TheForm(form)) = cx.try_global() else { return };
    let _ = form.clone().update(cx, |form, cx| form.show(purpose, title, privacy, window, cx));
}

impl PlaylistForm {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(TheForm(cx.weak_entity()));
        Self {
            backend: cx.global::<Backend>().clone(),
            open: None,
            presence: Presence::hidden().lasting(OPEN, CLOSE),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    fn show(
        &mut self,
        purpose: Purpose,
        title: SharedString,
        privacy: Option<Privacy>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One is on its way, and it says itself how that went.
        if self.open.as_ref().is_some_and(|open| open.is_sending) {
            return;
        }
        let keyboard = TextInputConfiguration {
            suggestions: true,
            autocorrect: true,
            autocapitalize: Autocapitalize::Sentences,
            input_action: TextInputAction::Done,
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::new(text::playlist::NAME.get(), cx).with_keyboard(keyboard);
            input.set_text(title, cx);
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
        self.open = Some(Open { purpose, input, privacy, is_sending: false, trouble: None, _edits: edits });
        self.presence.set(true);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.presence.set(false);
            window.blur(cx);
            cx.notify();
        }
    }

    fn name(&self, cx: &App) -> Option<String> {
        let name = self.open.as_ref()?.input.read(cx).text().trim();
        (!name.is_empty()).then(|| name.chars().take(LONGEST).collect())
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.name(cx).filter(|_| self.is_open()) else { return };
        let Some(open) = self.open.as_mut().filter(|open| !open.is_sending) else { return };
        match &open.purpose {
            Purpose::Create(videos) => {
                let (videos, privacy) = (videos.clone(), open.privacy.unwrap_or_default());
                self.create(name, privacy, videos, window, cx);
            }
            Purpose::Edit { title, privacy, on_change } => {
                let change = DetailsChange {
                    title: (name != **title).then_some(name),
                    privacy: open.privacy.filter(|now| privacy.is_some_and(|old| old != *now)),
                    description: None,
                };
                let on_change = on_change.clone();
                self.close(window, cx);
                if change != DetailsChange::default() {
                    cx.defer(move |cx| on_change(change, cx));
                }
            }
        }
    }

    fn create(
        &mut self,
        name: String,
        privacy: Privacy,
        videos: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        let Some(open) = &mut self.open else { return };
        open.is_sending = true;
        open.trouble = None;
        let youtube = self.backend.youtube.clone();
        let done = match videos.is_empty() {
            true => text::playlist::CREATED.get().to_owned(),
            false => text::playlist::saved_to(&name),
        };
        let sent = self.backend.run(async move { Ok(youtube.create_playlist(&who, &name, privacy, &videos).await) });
        cx.spawn_in(window, async move |this, cx| {
            let created = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(open) = &mut this.open {
                    open.is_sending = false;
                }
                let text: SharedString = match created {
                    Ok(_) => done.into(),
                    Err(EditFailure::Refused(error)) => {
                        log::warn!("a playlist wasn't created: {error:#}");
                        let trouble = text::playlist::NOT_CREATED_SHORT;
                        // Another try can't make a second one.
                        if let Some(open) = this.open.as_mut().filter(|_| this.presence.is_shown()) {
                            open.trouble = Some(trouble);
                        } else {
                            Notice::tell(text::playlist::NOT_CREATED.get(), cx);
                        }
                        return cx.notify();
                    }
                    Err(EditFailure::Unclear(error)) => {
                        log::warn!("the answer to a new playlist got lost: {error:#}");
                        text::playlist::UNCLEAR_CREATED.get().into()
                    }
                };
                this.close(window, cx);
                Notice::tell(text, cx);
                OwnPlaylists::of(cx).update(cx, OwnPlaylists::lists_changed);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn render_choice(&self, index: usize, choice: Privacy, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_chosen = self.open.as_ref().is_some_and(|open| open.privacy == Some(choice));
        let (icon, name, meaning) = privacy_words(choice);
        div()
            .id(("privacy", index))
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_selected(is_chosen)
            .flex_none()
            .tall(CHOICE)
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap(px(SIDE))
            .ripples(theme)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(open) = this.open.as_mut().filter(|open| !open.is_sending) {
                    open.privacy = Some(choice);
                    cx.notify();
                }
            }))
            .child(icon.view(24.0, theme.text))
            .child(
                div().flex_1().min_w_0().text_size(px(16.0)).line_height(px(20.0)).child(name).child(
                    div().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(meaning),
                ),
            )
            .when(is_chosen, |row| row.child(Icon::Check.view(24.0, theme.text)))
    }
}

fn button(id: &'static str, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tall(BUTTON)
        .px(px(SIDE))
        .flex()
        .items_center()
        .rounded_full()
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
        .child(label)
}

impl Render for PlaylistForm {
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
        let can_save = !open.is_sending && self.name(cx).is_some();
        let (heading, verb) = match &open.purpose {
            Purpose::Create(_) if open.is_sending => (text::playlist::CREATE, text::playlist::CREATING),
            Purpose::Create(_) => (text::playlist::CREATE, text::playlist::CREATE_BUTTON),
            Purpose::Edit { .. } => (text::playlist::EDIT, text::playlist::SAVE_BUTTON),
        };
        let field = div()
            .id("playlist-name")
            .key_context(SUBMITS)
            .on_action(cx.listener(|this, _: &Submit, window, cx| this.save(window, cx)))
            .mx(px(SIDE))
            .h(px(around(FIELD, 16.0)))
            .px_3()
            .rounded(px(8.0))
            .bg(theme.chip)
            .text_size(px(16.0))
            .child(div().relative().size_full().child(open.input.clone()).child(menu_area(open.input.clone())));
        let choices = open.privacy.map(|_| {
            let choices = CHOICES.into_iter().enumerate();
            let choices = choices.map(|(index, choice)| self.render_choice(index, choice, &theme, cx));
            div().pt_2().flex().flex_col().children(choices.collect::<Vec<_>>())
        });
        let save = button("save-playlist-form", verb.get(), &theme)
            .bg(theme.inverse)
            .text_color(theme.inverse_text)
            .lights_up_in(theme.inverse_text)
            .when(!can_save, |button| button.opacity(0.4))
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        let cancel = button("cancel-playlist-form", word(Word::Cancel, cx), &theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let heading =
            div().px(px(SIDE)).pt_4().pb_3().text_size(px(18.0)).font_weight(FontWeight::BOLD).child(heading.get());
        let trouble = open.trouble.map(|text| div().px(px(SIDE)).pt_2().text_size(px(14.0)).child(text.get()));
        let tallest = window.viewport_size().height - safe.top - below;
        let body = div()
            .id("playlist-form")
            .w_full()
            .max_h(tallest)
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .child(heading)
            .child(field)
            .children(trouble)
            .children(choices)
            .child(div().p(px(SIDE)).flex().justify_end().gap_2().child(cancel).child(save));
        page.child(
            div()
                .id("form-shade")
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
