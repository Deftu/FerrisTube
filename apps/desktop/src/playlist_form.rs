use ferristube_innertube::{DetailsChange, EditFailure, Privacy};
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Role, ScrollHandle, SharedString, Stateful, Subscription, Window, div, point, px, transparent_black,
};

use crate::backend::Backend;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::icons::Icon;
use crate::library::on_library_change;
use crate::motion::{Look, Presence};
use crate::navigation::PageEvent;
use crate::text_input::TextInput;
use crate::theme::Theme;

const WIDTH: f32 = 440.0;
const MAX_TITLE: usize = 150;
const MAX_DESCRIPTION: usize = 5000;
const CHOICES: [Privacy; 3] = [Privacy::Public, Privacy::Unlisted, Privacy::Private];

// Asks for what a playlist is called and who can see it.
pub struct PlaylistForm {
    backend: Backend,
    presence: Presence,
    purpose: Purpose,
    title: Entity<TextInput>,
    description: Entity<TextInput>,
    privacy: Privacy,
    choices: FocusHandle,
    cancel: FocusHandle,
    save: FocusHandle,
    scroll: ScrollHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    is_saving: bool,
    _inputs: [Subscription; 2],
}

enum Purpose {
    // With these videos in it.
    Create { heading: &'static str, video_ids: Vec<String> },
    Edit(Details),
}

#[derive(Clone, Default)]
pub struct Details {
    pub title: String,
    pub description: String,
    pub privacy: Option<Privacy>,
}

pub enum FormEvent {
    Created,
    Changed(DetailsChange),
}

impl EventEmitter<PageEvent> for PlaylistForm {}
impl EventEmitter<FormEvent> for PlaylistForm {}

impl PlaylistForm {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| TextInput::new("Choose a title", cx));
        let description = cx.new(|cx| TextInput::with_lines("Add a description", cx));
        Self {
            backend: cx.global::<Backend>().clone(),
            presence: Presence::hidden(),
            purpose: Purpose::Create { heading: "", video_ids: Vec::new() },
            privacy: Privacy::Private,
            choices: cx.focus_handle(),
            cancel: cx.focus_handle(),
            save: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            back: None,
            is_saving: false,
            _inputs: [&title, &description].map(|input| cx.observe(input, |_, _, cx| cx.notify())),
            title,
            description,
        }
    }

    pub fn create(
        &mut self,
        heading: &'static str,
        video_ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open(Purpose::Create { heading, video_ids }, Details::default(), window, cx);
    }

    pub fn edit(&mut self, details: Details, window: &mut Window, cx: &mut Context<Self>) {
        self.open(Purpose::Edit(details.clone()), details, window, cx);
    }

    fn open(&mut self, purpose: Purpose, details: Details, window: &mut Window, cx: &mut Context<Self>) {
        self.purpose = purpose;
        self.is_saving = false;
        self.privacy = details.privacy.unwrap_or_default();
        self.title.update(cx, |input, cx| input.set_text(details.title, cx));
        self.description.update(cx, |input, cx| input.set_text(details.description, cx));
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.presence.set(true);
        self.back = window.focused(cx);
        window.focus(&self.title.focus_handle(cx), cx);
        cx.notify();
    }

    // Nothing if there's no form to draw.
    pub fn look(&self, cx: &App) -> Option<Look> {
        self.presence.look(cx)
    }

    // For when what it's about is gone.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(cx);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
    }

    fn read_title(&self, cx: &App) -> Option<String> {
        let title = self.title.read(cx).text().trim();
        (!title.is_empty()).then(|| title.chars().take(MAX_TITLE).collect())
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self.read_title(cx).filter(|_| !self.is_saving && self.presence.is_shown()) else { return };
        match &self.purpose {
            Purpose::Create { video_ids, .. } => self.send(title, video_ids.clone(), window, cx),
            Purpose::Edit(old) => {
                let text = self.description.read(cx).text().trim();
                let description: String = text.chars().take(MAX_DESCRIPTION).collect();
                let change = DetailsChange {
                    title: (title != old.title).then_some(title),
                    description: (description != old.description.trim()).then_some(description),
                    privacy: Some(self.privacy).filter(|privacy| old.privacy.is_some_and(|old| old != *privacy)),
                };
                self.close(window, cx);
                if change != DetailsChange::default() {
                    cx.emit(FormEvent::Changed(change));
                }
            }
        }
    }

    fn send(&mut self, title: String, video_ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        self.is_saving = true;
        let (youtube, privacy) = (self.backend.youtube.clone(), self.privacy);
        let done = if video_ids.is_empty() { "Playlist created".into() } else { format!("Saved to {title}") };
        let created =
            self.backend.run(async move { Ok(youtube.create_playlist(&who, &title, privacy, &video_ids).await) });
        cx.spawn_in(window, async move |this, cx| {
            let created = created.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_saving = false;
                // Another try could create a second one.
                let is_over = !matches!(created, Err(EditFailure::Refused(_)));
                if is_over {
                    on_library_change(cx);
                    this.close(window, cx);
                    cx.emit(FormEvent::Created);
                }
                let notice = match created {
                    Ok(_) => done.into(),
                    Err(failure) => {
                        log::error!("the playlist wasn't created: {failure}");
                        match failure {
                            EditFailure::Refused(_) => "The playlist wasn't created. Try again.".into(),
                            EditFailure::Unclear(_) => {
                                "YouTube didn't answer. Look for the playlist before you create it again.".into()
                            }
                        }
                    }
                };
                cx.emit(PageEvent::Notice(notice));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let is_edit = matches!(self.purpose, Purpose::Edit(_));
        let has_choices = self.has_choices();
        [
            Some(self.title.focus_handle(cx)),
            is_edit.then(|| self.description.focus_handle(cx)),
            has_choices.then(|| self.choices.clone()),
            Some(self.cancel.clone()),
            Some(self.save.clone()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    // In a low window not all of it fits.
    fn show_focused(&self, window: &Window, cx: &App) {
        if self.choices.is_focused(window) {
            self.scroll.scroll_to_bottom();
        } else if [&self.title, &self.description].iter().any(|input| input.focus_handle(cx).is_focused(window)) {
            self.scroll.set_offset(point(px(0.0), px(0.0)));
        }
    }

    // YouTube may not have said who can see it now.
    fn has_choices(&self) -> bool {
        !matches!(&self.purpose, Purpose::Edit(Details { privacy: None, .. }))
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.stops(cx);
        match frame_key(event, &stops.iter().collect::<Vec<_>>(), window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => self.show_focused(window, cx),
            None => match event.keystroke.key.as_str() {
                "enter" if self.title.focus_handle(cx).is_focused(window) => self.save(window, cx),
                key @ ("up" | "down") if self.choices.is_focused(window) => {
                    let now = CHOICES.iter().position(|choice| *choice == self.privacy).unwrap_or(0);
                    let step = if key == "up" { CHOICES.len() - 1 } else { 1 };
                    self.privacy = CHOICES[(now + step) % CHOICES.len()];
                    cx.notify();
                }
                _ => return,
            },
        }
        cx.stop_propagation();
    }

    fn render_choice(&self, index: usize, choice: Privacy, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_chosen = choice == self.privacy;
        let hover = theme.chip;
        let (icon, name, meaning) = describe(choice);
        let row = if is_chosen {
            focusable(("privacy", index), theme).track_focus(&self.choices)
        } else {
            div().id(("privacy", index)).border_2().border_color(transparent_black()).cursor_pointer()
        };
        row.role(Role::RadioButton)
            .px_3()
            .py_1()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(8.0))
            .when(is_chosen, |row| row.bg(theme.chip))
            .hover(move |style| style.bg(hover))
            .child(icon.view(24.0, theme.text))
            .child(
                div().flex_1().min_w_0().child(name).child(
                    div().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(meaning),
                ),
            )
            .when(is_chosen, |row| row.child(Icon::Check.view(20.0, theme.text)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.privacy = choice;
                window.focus(&this.choices, cx);
                cx.notify();
            }))
    }
}

// As the website puts it.
pub fn describe(privacy: Privacy) -> (Icon, &'static str, &'static str) {
    match privacy {
        Privacy::Public => (Icon::Country, "Public", "Anyone can search for and view"),
        Privacy::Unlisted => (Icon::Link, "Unlisted", "Anyone with the link can view"),
        Privacy::Private => (Icon::Lock, "Private", "Only you can view"),
    }
}

fn frame(id: &'static str, input: &Entity<TextInput>, theme: &Theme, window: &Window, cx: &App) -> Stateful<Div> {
    let focus = input.focus_handle(cx);
    let color = if focus.is_focused(window) { theme.link } else { theme.outline };
    div().id(id).px_3().rounded(px(8.0)).border_1().border_color(color).on_mouse_down(
        MouseButton::Left,
        move |_, window, cx| {
            window.focus(&focus, cx);
            window.prevent_default();
        },
    )
}

fn label(text: &'static str) -> Div {
    div().pt_4().pb_1().font_weight(FontWeight::MEDIUM).child(text)
}

impl Render for PlaylistForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let can_save = !self.is_saving && self.read_title(cx).is_some();
        let (heading, verb): (SharedString, _) = match &self.purpose {
            Purpose::Create { heading, .. } if self.is_saving => ((*heading).into(), "Creating..."),
            Purpose::Create { heading, .. } => ((*heading).into(), "Create"),
            Purpose::Edit(_) => ("Edit playlist".into(), "Save"),
        };
        let title = frame("title", &self.title, theme, window, cx)
            .h(px(40.0))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().h_full().child(self.title.clone()));
        let description = matches!(self.purpose, Purpose::Edit(_)).then(|| {
            div().child(label("Description")).child(
                frame("description", &self.description, theme, window, cx)
                    .py_2()
                    .min_h(px(72.0))
                    .max_h(px(160.0))
                    .overflow_y_scroll()
                    .child(self.description.clone()),
            )
        });
        let choices = self.has_choices().then(|| {
            let choices = CHOICES.into_iter().enumerate();
            div().child(label("Visibility")).child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(choices.map(|(index, choice)| self.render_choice(index, choice, theme, cx))),
            )
        });
        let cancel = dialog_button("cancel", "Cancel", theme)
            .track_focus(&self.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let save = dialog_button("save", verb, theme)
            .track_focus(&self.save)
            .text_color(theme.link)
            .when(!can_save, |save| save.opacity(0.5).cursor_default())
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        let body = div().child(label("Title")).child(title).children(description).children(choices);
        let dialog =
            Dialog { look, width: WIDTH, title: heading, body: body.into_any_element(), buttons: vec![cancel, save] };
        let this = cx.weak_entity();
        let dialog = dialog.view_scrolled(Some(&self.scroll), theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}
