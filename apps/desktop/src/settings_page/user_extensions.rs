use std::path::PathBuf;
use std::ptr;

use ferristube_backend::{Word, word};
use ferristube_extension::Kind;
use ferristube_innertube::Question;
use ferristube_wasm::{Broken, Slot};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, EventEmitter, ExternalPaths, FontWeight, PathPromptOptions, Role, ScrollHandle,
    SharedString, Toggled, Window, div, img, px,
};

use super::SettingsPage;
use super::buttons::button;
use super::list::List;
use super::rows::{card, dependent, heading, row};
use super::secret::Secret;
use super::text::Text;
use crate::browser::{open_in_browser, package_path};
use crate::form::{dropdown, focusable, menu, menu_entry, switch_track};
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;
use crate::user_extensions::{CardPlace, Preference, UserExtension, UserExtensions};

pub const INSTALL: (&str, &str) = ("install-extension", "Install from file");
const INTRO: &str = "Extensions show more about what you watch. Anyone can write one, so only install files from \
                     people you trust.";
const DROP: &str = "You can also drop a .ferristube file on this page.";
const PRIVATE: &str = "Otherwise it hears nothing while one of them plays.";
const PRIVATE_CONTROL: &str = "Otherwise it can still control them, but isn't told which one it is.";
const PRIVATE_PICTURE: &str = "Not just which one plays, but also the parts of the picture that it watches.";
const PRIVATE_FIRST: &str = "Turn on the switch above first.";
const TEXT_HEIGHT: f32 = 240.0;
const ICON: f32 = 40.0;
// No setting of an extension can have a colon in its id.
const PLACE: &str = "place:";
const SPOTS: &str = "spots:";
const FADES: &str = "fades:";
const HEARS_PRIVATE: &str = "hears-private:";
const SEES_PRIVATE: &str = "sees-private:";

// The window for it belongs to the whole app, because a file can be opened from anywhere.
pub struct OfferExtension(pub PathBuf);

impl EventEmitter<OfferExtension> for SettingsPage {}

// Which extension is unfolded on the page.
pub struct Opened {
    id: SharedString,
    more: Option<More>,
    scroll: ScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum More {
    Licenses,
    Log,
}

impl SettingsPage {
    // The fields for the options of what is installed now.
    pub(super) fn follow_user_extensions(&mut self, cx: &mut Context<Self>) {
        let infos: Vec<_> = UserExtensions::get(cx).all().iter().map(|extension| extension.info).collect();
        for info in infos {
            if self.known_infos.iter().any(|known| ptr::eq(*known, info)) {
                continue;
            }
            // Another version can have other options.
            self.known_infos.retain(|known| known.id != info.id);
            self.known_infos.push(info);
            self.secrets.retain(|secret| secret.extension() != info.id);
            self.lists.retain(|list| list.extension() != info.id);
            self.texts.retain(|text| text.extension() != info.id);
            let secrets = info.options.iter().filter(|option| matches!(option.kind, Kind::Secret { .. }));
            self.secrets.extend(secrets.map(|option| Secret::new((info.id, option.id), cx)));
            self.lists.extend(List::all(info, cx));
            self.texts.extend(Text::all(info, cx));
        }
        cx.notify();
    }

    // From the menu of one of its cards.
    pub fn show_extension(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if let Some(page) = self.pages.iter().position(|entry| entry.page.is_user_extensions()) {
            self.show(page, cx);
        }
        self.opened = Some(Opened { id: id.clone(), more: None, scroll: ScrollHandle::new() });
        cx.notify();
    }

    fn choose_extension(cx: &Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an extension".into()),
        };
        cx.spawn(async move |this, cx| {
            let Ok(asked) = this.update(cx, |_, cx| cx.prompt_for_paths(options)) else { return };
            match asked.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = this.update(cx, |_, cx| cx.emit(OfferExtension(path)));
                    }
                }
                Ok(Err(error)) => log::error!("asking for an extension: {error:#}"),
                _ => {}
            }
        })
        .detach();
    }

    // Takes files anywhere on the page.
    pub(super) fn with_drop(page: Div, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.chip;
        page.drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(hover)).on_drop(cx.listener(
            |_, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().iter();
                let package = paths.filter_map(|path| package_path(path.to_str()?)).next();
                if let Some(package) = package {
                    cx.emit(OfferExtension(package));
                }
            },
        ))
    }

    pub(super) fn render_user_extensions(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let extensions = UserExtensions::get(cx);
        let (id, name) = INSTALL;
        let install = self
            .reachable(button(id, name, theme), id, true)
            .on_click(cx.listener(|_, _, _, cx| Self::choose_extension(cx)));
        let install = div()
            .mt_4()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_4()
            .child(self.marked(div().relative().child(install), id, theme, cx))
            .child(div().text_color(theme.text_secondary).child(DROP));
        let is_empty = extensions.all().is_empty() && extensions.broken().is_empty();
        let rows = extensions.all().iter().enumerate();
        let rows = rows.map(|(index, extension)| self.render_user_extension(index, extension, theme, window, cx));
        let broken = extensions.broken().iter().enumerate();
        let broken = broken.map(|(index, broken)| self.render_broken(index, broken, theme, cx));
        div()
            .child(div().text_color(theme.text_secondary).child(INTRO))
            .child(install)
            .child(div().mt_6().flex().flex_col().gap_3().children(rows).children(broken))
            .when(is_empty, |page| {
                page.child(div().text_color(theme.text_secondary).child("You haven't installed any extensions."))
            })
    }

    fn render_user_extension(
        &self,
        index: usize,
        extension: &UserExtension,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = extension.id.clone();
        let opened = self.opened.as_ref().filter(|opened| opened.id == id);
        let is_on = extension.is_on;
        let about = format!("{} by {}", extension.manifest.version, extension.manifest.author);
        let trouble = extension.trouble.as_ref().map(|trouble| {
            let turned = id.clone();
            let text = if is_on { trouble.clone() } else { format!("Turned off. {trouble}").into() };
            div().pt_2().flex().flex_wrap().items_center().gap_3().child(div().child(text)).when(!is_on, |line| {
                line.child(button("turn-on-again", "Turn on again", theme).on_click(move |_, _, cx| {
                    turn(&turned, true, cx);
                }))
            })
        });
        let (switched, unfolded) = (id.clone(), id.clone());
        let label = SharedString::from(format!("Use {}", extension.name));
        let switch = focusable("use", theme)
            .p_1()
            .rounded_full()
            .role(Role::Switch)
            .aria_label(label)
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .child(switch_track(is_on, theme))
            .on_click(move |_, _, cx| turn(&switched, !is_on, cx));
        let (icon, label) = match opened.is_some() {
            true => (Icon::ExpandLess, word(Word::ShowLess, cx)),
            false => (Icon::ExpandMore, word(Word::ShowMore, cx)),
        };
        let hover = theme.chip;
        let unfold = focusable("unfold", theme)
            .size(px(36.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .tooltip(tooltip(label.clone()))
            .aria_label(label)
            .child(icon.view(24.0, theme.text))
            .on_click(cx.listener(move |this, _, _, cx| {
                let was_open = this.opened.take().is_some_and(|opened| opened.id == unfolded);
                this.opened =
                    (!was_open).then(|| Opened { id: unfolded.clone(), more: None, scroll: ScrollHandle::new() });
                this.close_menu(cx);
            }));
        let head = div()
            .p_3()
            .flex()
            .items_center()
            .gap_3()
            .child(img(extension.icon.clone()).flex_none().size(px(ICON)).rounded(px(8.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(extension.name.clone()))
                    .child(div().truncate().text_color(theme.text_secondary).child(about))
                    .children(trouble),
            )
            .child(switch)
            .child(unfold);
        div()
            .id(("user-extension", index))
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.outline)
            .when(extension.is_busy, |view| view.opacity(0.6))
            .child(head)
            .children(opened.map(|opened| self.render_opened(opened, extension, theme, window, cx)))
            .into_any_element()
    }

    fn render_opened(
        &self,
        opened: &Opened,
        extension: &UserExtension,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let manifest = &extension.manifest;
        let mut permissions = manifest.permissions.in_words();
        if permissions.is_empty() {
            permissions.push("Can only show cards and keep its own data".into());
        }
        permissions.extend(manifest.permissions.notes().map(Into::into));
        let permissions = permissions.into_iter().map(|line| {
            div()
                .flex()
                .gap_3()
                .child(Icon::Check.view(20.0, theme.text).flex_none())
                .child(div().flex_1().min_w_0().child(line))
        });
        let more = |what: More, label: &'static str, id: &'static str| {
            button(id, label, theme).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(opened) = &mut this.opened {
                    opened.more = (opened.more != Some(what)).then_some(what);
                    opened.scroll = ScrollHandle::new();
                }
                cx.notify();
            }))
        };
        let (id, name) = (extension.id.clone(), extension.name.clone());
        let remove = button("remove-extension", "Remove", theme).on_click(cx.listener(move |this, _, window, cx| {
            this.ask_to_remove_extension(id.clone(), &name, window, cx);
        }));
        let website = manifest.website.clone().map(|address| {
            button("extension-website", "Website", theme)
                .tooltip(tooltip(address.clone()))
                .child(Icon::External.view(16.0, theme.text))
                .on_click(move |_, _, cx| open_in_browser(&address, cx))
        });
        let text = opened.more.map(|more| {
            let lines: SharedString = match more {
                More::Licenses => {
                    let texts = extension.licenses.iter().map(|(name, text)| format!("{name}\n\n{text}"));
                    texts.collect::<Vec<_>>().join("\n\n").into()
                }
                More::Log => match UserExtensions::get(cx).log(&extension.id) {
                    lines if lines.is_empty() => "Nothing yet.".into(),
                    lines => lines.join("\n").into(),
                },
            };
            div()
                .id("extension-text")
                .selectable(true)
                .mt_3()
                .p_3()
                .max_h(px(TEXT_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(&opened.scroll)
                .rounded(px(8.0))
                .bg(theme.chip)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .child(lines)
        });
        div()
            .px_4()
            .pb_4()
            .child(div().selectable(true).child(manifest.description.clone()))
            .child(div().pt_4().flex().flex_col().gap_1().children(permissions))
            .children(self.render_own_choices(extension, theme, window, cx))
            .when(!extension.info.options.is_empty(), |view| {
                view.child(self.render_options(extension.info, extension.is_on, theme, window, cx))
            })
            .child(
                div()
                    .mt_6()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(website)
                    .child(more(More::Licenses, "Licenses", "extension-licenses"))
                    .child(more(More::Log, "Log", "extension-log"))
                    .child(remove),
            )
            .children(text)
    }

    // What FerrisTube itself offers for every extension, as far as it applies to this one.
    fn render_own_choices(
        &self,
        extension: &UserExtension,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let preference = UserExtensions::preference(&extension.id, cx);
        let is_on_video = extension.has_slot(Slot::Video);
        let hears = extension.manifest.permissions.playing;
        let switch = |id: &'static str, name: &'static str, hint, is_on: bool, change: fn(&mut Preference, bool)| {
            let extension = extension.id.clone();
            self.switch_row(id, name, hint, is_on, true, theme, cx).on_click(move |_, _, cx| {
                UserExtensions::of(cx).update(cx, |extensions, cx| {
                    extensions.prefer(&extension, |preference| change(preference, !is_on), cx);
                });
            })
        };
        let place = extension.places().next().map(|_| {
            let control = self.render_place(extension, theme, window, cx);
            row((PLACE, 1_usize), "Cards", None, theme).child(control).into_any_element()
        });
        let fades = is_on_video.then(|| {
            let hint = Some("They come and go with the controls.");
            switch(
                FADES,
                "Hide cards on the video while you only watch",
                hint,
                preference.fades,
                |preference, is_on| {
                    preference.fades = is_on;
                },
            )
        });
        let spots = (is_on_video && hears).then(|| {
            let hint = Some("They say something when you point at them.");
            switch(SPOTS, "Spots on the video", hint, !preference.hides_spots, |preference, is_on| {
                preference.hides_spots = !is_on;
            })
        });
        let controls = extension.manifest.permissions.control;
        let private = (hears || controls).then(|| {
            let hint = Some(if controls { PRIVATE_CONTROL } else { PRIVATE });
            let name = "Tell it about private and unlisted videos";
            switch(HEARS_PRIVATE, name, hint, preference.hears_private, |preference, is_on| {
                preference.hears_private = is_on;
                // Whoever turns this on again some day hasn't agreed to that one.
                preference.sees_private &= is_on;
            })
        });
        let private_picture = extension.manifest.permissions.picture.then(|| {
            let is_usable = preference.hears_private;
            let hint = Some(if is_usable { PRIVATE_PICTURE } else { PRIVATE_FIRST });
            let (name, is_on) = ("Let it see private and unlisted videos", is_usable && preference.sees_private);
            let extension = extension.id.clone();
            let row = self.switch_row(SEES_PRIVATE, name, hint, is_on, is_usable, theme, cx);
            let row = row.on_click(move |_, _, cx| {
                UserExtensions::of(cx).update(cx, |extensions, cx| {
                    extensions.prefer(&extension, |preference| preference.sees_private = is_usable && !is_on, cx);
                });
            });
            dependent(row, is_usable).into_any_element()
        });
        let switches = [fades, spots, private].into_iter().flatten().map(IntoElement::into_any_element);
        let rows: Vec<_> = place.into_iter().chain(switches).chain(private_picture).collect();
        let title = heading("In FerrisTube", None, theme);
        (!rows.is_empty()).then(|| div().child(title).child(card(theme).children(rows)))
    }

    fn render_place(&self, extension: &UserExtension, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let id = (extension.info.id, PLACE);
        let chosen = extension.place(cx);
        let button = dropdown(PLACE, chosen.name(), theme).on_click(cx.listener(move |this, _, _, cx| {
            this.open_menu = (this.open_menu != Some(id)).then_some(id);
            cx.notify();
        }));
        let menu = (self.open_menu == Some(id)).then(|| {
            let places = extension.places().chain([CardPlace::Hidden]).enumerate();
            let entries = places.map(|(index, place)| {
                let extension = extension.id.clone();
                menu_entry(index, place.name(), place == chosen, theme).on_click(cx.listener(move |this, _, _, cx| {
                    this.close_menu(cx);
                    UserExtensions::of(cx).update(cx, |extensions, cx| {
                        extensions.prefer(&extension, |preference| preference.place = Some(place), cx);
                    });
                }))
            });
            let this = cx.weak_entity();
            menu(entries.collect(), theme, window, move |_, cx| {
                let _ = this.update(cx, |this, cx| this.close_menu(cx));
            })
        });
        div().relative().flex_none().child(button).children(menu)
    }

    fn render_broken(&self, index: usize, broken: &Broken, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let id = SharedString::from(broken.id.clone());
        let reason = format!("This extension can't be used: {}. Install it again, or remove it.", broken.reason);
        div()
            .id(("broken-extension", index))
            .p_4()
            .flex()
            .items_center()
            .gap_4()
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.outline)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(id.clone()))
                    .child(div().text_color(theme.text_secondary).child(reason)),
            )
            .child(button("remove-broken", "Remove", theme).on_click(cx.listener(move |this, _, window, cx| {
                this.ask_to_remove_extension(id.clone(), &id, window, cx);
            })))
            .into_any_element()
    }

    fn ask_to_remove_extension(&self, id: SharedString, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: format!("Remove {name}?"),
            lines: vec!["Its settings and everything it has saved are deleted too.".into()],
            answer: "Remove".into(),
        };
        let remove = move |_: &mut Window, cx: &mut App| {
            UserExtensions::of(cx).update(cx, |extensions, cx| extensions.remove(&id, cx));
        };
        self.confirm.update(cx, |confirm, cx| confirm.ask(question, remove, window, cx));
    }
}

fn turn(id: &SharedString, is_on: bool, cx: &mut App) {
    UserExtensions::of(cx).update(cx, |extensions, cx| extensions.turn(id, is_on, cx));
}
