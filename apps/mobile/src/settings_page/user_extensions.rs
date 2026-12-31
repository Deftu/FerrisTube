use std::ptr;
use std::rc::Rc;
use std::time::Duration;

use ferristube_extension::{Added, Entry as Listed, Info, Kind, OptionInfo, Options, Value};
use ferristube_phone_sys::pick_file;
use ferristube_ui::icons::Icon;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::Theme;
use ferristube_wasm::Broken;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Autocapitalize, Context, Div, Entity, Role, SharedString, Stateful, Subscription, TextInputAction,
    TextInputConfiguration, Window, div, img, px, unread,
};

use super::rows::{OFF, SIDE, heading, leads, row, switch_row, value};
use super::{Place, SettingsEvent, SettingsPage};
use crate::destination::{Destination, PageEvent};
use crate::field::{SUBMITS, Submit, menu_area};
use crate::letters::{Grows, around};
use crate::press::Touchable;
use crate::sheet::{Entry, Menu, Sheet};
use crate::soon::wide_button;
use crate::tools::Tools;
use crate::top_bar::icon_button;
use crate::user_extensions::{UserExtension, UserExtensions};

const INTRO: &str = "Extensions show more about what you watch, or control how it plays. Anyone can write one, so only \
                     install files from people you trust.";
const PRIVATE: &str = "Otherwise it hears nothing while one of them plays.";
const PRIVATE_CONTROL: &str = "Otherwise it can still control them, but isn't told which one it is.";
const ICON: f32 = 40.0;
const ROW: f32 = 64.0;
// More than this many don't fit into a menu.
const MOST_STEPS: f64 = 40.0;
// After the last letter.
const SAVES_AFTER: Duration = Duration::from_millis(600);

// The fields for what is typed into the options of what is installed.
#[derive(Default)]
pub struct Fields {
    known: Vec<&'static Info>,
    all: Vec<Field>,
}

struct Field {
    info: &'static Info,
    option: &'static str,
    is_list: bool,
    input: Entity<TextInput>,
    problem: Option<&'static str>,
    // Counts the letters, so that only the last one saves.
    edits: usize,
    _edited: Subscription,
}

impl SettingsPage {
    pub(super) fn follow_extensions(&mut self, cx: &mut Context<Self>) {
        let infos: Vec<_> = UserExtensions::get(cx).all().iter().map(|extension| extension.info).collect();
        for info in infos {
            if self.fields.known.iter().any(|known| ptr::eq(*known, info)) {
                continue;
            }
            // Another version can have other options.
            self.fields.known.retain(|known| known.id != info.id);
            self.fields.known.push(info);
            self.fields.all.retain(|field| field.info.id != info.id);
            for option in info.options {
                let (hint, is_list) = match option.kind {
                    Kind::Text { hint } => (hint, false),
                    Kind::List { hint, .. } => (hint, true),
                    _ => continue,
                };
                let field = Field::new(info, option.id, hint, is_list, cx);
                self.fields.all.push(field);
            }
        }
        // It can have been removed.
        if matches!(self.place, Place::Extension | Place::ExtensionLicences) && self.extension(cx).is_none() {
            self.place = Place::Extensions;
        }
        cx.notify();
    }

    fn extension<'a>(&self, cx: &'a App) -> Option<&'a UserExtension> {
        UserExtensions::get(cx).find(self.opened.as_ref()?)
    }

    pub(super) fn extension_name(&self, cx: &App) -> SharedString {
        self.extension(cx).map(|extension| extension.name.clone()).unwrap_or_default()
    }

    fn pick_extension(cx: &mut Context<Self>) {
        let picked = pick_file();
        cx.spawn(async move |this, cx| {
            let Ok(picked) = picked.await else { return };
            let event = match picked {
                Ok(Some(path)) => SettingsEvent::Install(path),
                Ok(None) => return,
                Err(reason) => SettingsEvent::Refuse(reason.to_string().into()),
            };
            let _ = this.update(cx, |_, cx| cx.emit(event));
        })
        .detach();
    }

    pub(super) fn render_extensions(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let extensions = UserExtensions::get(cx);
        let install = row("install-extension", "Install from a file".into(), None, theme)
            .child(Icon::Add.view(24.0, theme.text))
            .on_click(cx.listener(|_, _, _, cx| Self::pick_extension(cx)));
        let is_empty = extensions.all().is_empty() && extensions.broken().is_empty();
        let rows = extensions.all().iter().enumerate();
        let rows = rows.map(|(index, extension)| {
            let id = extension.id.clone();
            Self::render_extension(index, extension, theme).on_click(cx.listener(move |this, _, _, cx| {
                this.opened = Some(id.clone());
                this.open(Place::Extension, cx);
            }))
        });
        let broken = extensions.broken().iter().enumerate();
        let broken = broken.map(|(index, broken)| Self::render_broken(index, broken, theme));
        div()
            .child(words(INTRO, theme))
            .child(install)
            .children(rows)
            .children(broken)
            .when(is_empty, |page| page.child(words("You haven't installed any extensions.", theme)))
    }

    fn render_extension(index: usize, extension: &UserExtension, theme: &Theme) -> Stateful<Div> {
        let about = match &extension.trouble {
            Some(trouble) => trouble.clone(),
            None => about(extension),
        };
        let line = div().text_size(px(13.0)).line_height(px(18.0)).text_color(theme.text_secondary);
        let is_on = if extension.is_on { "On" } else { "Off" };
        let row = div()
            .id(("extension", index))
            .role(Role::Button)
            .aria_label(extension.name.clone())
            .w_full()
            .tall(ROW)
            .px(px(SIDE))
            .py_2()
            .flex()
            .items_center()
            .gap_4()
            .ripples(theme)
            .child(img(extension.icon.clone()).flex_none().size(px(ICON)).rounded(px(8.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(16.0)).line_height(px(22.0)).child(extension.name.clone()))
                    .child(line.line_clamp(2).text_ellipsis().child(about)),
            )
            .child(value(is_on, theme));
        leads(row, theme)
    }

    fn render_broken(index: usize, broken: &Broken, theme: &Theme) -> Stateful<Div> {
        let id = SharedString::from(broken.id.clone());
        let reason = format!("This extension can't be used: {}. Install it again, or remove it.", broken.reason);
        let removed = id.clone();
        div()
            .id(("broken-extension", index))
            .pl(px(SIDE))
            .py_2()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(16.0)).line_height(px(22.0)).child(id))
                    .child(
                        div().text_size(px(13.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(reason),
                    ),
            )
            .child(
                icon_button("remove-broken", Icon::Delete, "Remove", 24.0, theme)
                    .on_click(move |_, _, cx| ask_to_remove(&removed, &removed, cx)),
            )
    }

    pub(super) fn render_one_extension(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let Some(extension) = self.extension(cx) else { return div() };
        let manifest = &extension.manifest;
        let (id, is_on) = (extension.id.clone(), extension.is_on);
        let switch = switch_row("extension", extension.name.clone(), None, is_on, theme).on_click(move |_, _, cx| {
            UserExtensions::of(cx).update(cx, |extensions, cx| extensions.turn(&id, !is_on, cx));
        });
        let trouble = extension.trouble.clone().map(|trouble| {
            div()
                .mx(px(SIDE))
                .my_2()
                .p_3()
                .flex()
                .gap_3()
                .rounded(px(12.0))
                .bg(theme.chip)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(Icon::Info.view(20.0, theme.text).flex_none())
                .child(div().flex_1().min_w_0().child(trouble))
        });
        let mut permissions = manifest.permissions.in_words();
        if permissions.is_empty() {
            permissions.push("Can only show cards and keep its own data".into());
        }
        let permissions = permissions.into_iter().map(|line| {
            div()
                .px(px(SIDE))
                .py_1()
                .flex()
                .gap_3()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .child(Icon::Check.view(20.0, theme.text).flex_none())
                .child(div().flex_1().min_w_0().child(line))
        });
        let website = manifest.website.clone().map(|address| {
            leads(row("extension-website", "Website".into(), None, theme), theme)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(address.clone())))))
        });
        let licences = extension.licenses.clone();
        let licences = (!licences.is_empty()).then(|| {
            leads(row("extension-licences", "Licences".into(), None, theme), theme).on_click(cx.listener(
                move |this, _, _, cx| {
                    let texts = licences.iter().map(|(name, text)| format!("{name}\n\n{text}"));
                    this.licences.show(&texts.collect::<Vec<_>>().join("\n\n"));
                    this.open(Place::ExtensionLicences, cx);
                },
            ))
        });
        let (id, name) = (extension.id.clone(), extension.name.clone());
        let remove = row("remove-extension", "Remove".into(), None, theme)
            .child(Icon::Delete.view(24.0, theme.text))
            .on_click(move |_, _, cx| ask_to_remove(&id, &name, cx));
        let page = div()
            .child(switch)
            .children(trouble)
            .child(words(about(extension), theme))
            .child(div().px(px(SIDE)).text_size(px(14.0)).line_height(px(20.0)).child(manifest.description.clone()))
            .children(self.render_extension_options(extension, theme, cx))
            .child(heading("In FerrisTube"))
            .children(Self::render_own_choices(extension, theme, cx))
            .child(heading("What it may do"))
            .children(permissions)
            .children(manifest.permissions.notes().map(|note| words(note, theme)))
            .child(heading("About"))
            .children(website)
            .children(licences)
            .child(remove);
        // While its files change, nothing here can be pressed.
        if extension.is_busy {
            return div()
                .relative()
                .child(page.opacity(OFF))
                .child(div().absolute().inset_0().block_mouse_except_scroll());
        }
        page
    }

    // What FerrisTube itself offers for every extension.
    fn render_own_choices(extension: &UserExtension, theme: &Theme, cx: &App) -> Vec<Stateful<Div>> {
        let preference = UserExtensions::preference(&extension.id, cx);
        let permissions = &extension.manifest.permissions;
        let (shown, private) = (extension.id.clone(), extension.id.clone());
        let is_shown = !preference.is_hidden;
        let cards = switch_row("shows-cards", "Show its cards".into(), None, is_shown, theme);
        let cards = cards.on_click(move |_, _, cx| {
            UserExtensions::of(cx).update(cx, |extensions, cx| {
                extensions.prefer(&shown, |preference| preference.is_hidden = is_shown, cx);
            });
        });
        let hears = (permissions.playing || permissions.control).then(|| {
            let note = if permissions.control { PRIVATE_CONTROL } else { PRIVATE };
            let (name, is_on) = ("Tell it about private and unlisted videos", preference.hears_private);
            switch_row("hears-private", name.into(), Some(note), is_on, theme).on_click(move |_, _, cx| {
                UserExtensions::of(cx).update(cx, |extensions, cx| {
                    extensions.prefer(&private, |preference| preference.hears_private = !is_on, cx);
                });
            })
        });
        [Some(cards), hears].into_iter().flatten().collect()
    }

    fn render_extension_options(&self, extension: &UserExtension, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let info = extension.info;
        let first = info.options.first()?;
        let options = Tools::options(info, cx);
        let title = (!matches!(first.kind, Kind::Heading)).then(|| heading("Options"));
        let rows = info.options.iter().map(|option| self.render_extension_option(info, option, options, theme, cx));
        let rows = div().relative().children(title).children(rows);
        if extension.is_on {
            return Some(rows);
        }
        // Whatever was chosen stays to be seen, but only counts once it's on.
        let cover = div().id("off").absolute().inset_0().block_mouse_except_scroll();
        Some(div().relative().child(unread(rows.opacity(OFF), true)).child(cover))
    }

    fn render_extension_option(
        &self,
        info: &'static Info,
        option: &'static OptionInfo,
        options: &Options,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (id, name) = (option.id, SharedString::from(option.name));
        match option.kind {
            Kind::Heading => heading(option.name).into_any_element(),
            Kind::Switch { .. } => {
                let is_on = options.is_on(info, id);
                switch_row(id, name, option.description, is_on, theme)
                    .on_click(move |_, _, cx| Self::set_option(info, id, Value::Switch(!is_on), cx))
                    .into_any_element()
            }
            Kind::Choice { choices, .. } => {
                let chosen = choices.iter().find(|choice| choice.id == options.choice(info, id));
                let shown = chosen.map_or("", |choice| choice.name);
                let offer = move |_: &mut Window, cx: &mut App| {
                    let options = Tools::options(info, cx);
                    let entries = choices.iter().map(|choice| {
                        let is_chosen = options.choice(info, id) == choice.id;
                        let pick = move |_: &mut Window, cx: &mut App| {
                            Self::set_option(info, id, Value::Choice(choice.id.to_owned()), cx);
                        };
                        Entry::choice(choice.name, is_chosen, Rc::new(pick))
                    });
                    let menu = Menu { title: Some(option.name.into()), entries: entries.collect(), ..Menu::default() };
                    Sheet::ask(menu, cx);
                };
                row(id, name, option.description, theme)
                    .child(value(shown, theme))
                    .on_click(move |_, window, cx| offer(window, cx))
                    .into_any_element()
            }
            Kind::Number { min, max, step, unit, .. } => {
                let now = options.number(info, id);
                let label =
                    move |number: f64| SharedString::from(format!("{} {unit}", rounded(number)).trim().to_owned());
                let offer = move |_: &mut Window, cx: &mut App| {
                    let entries = numbers(min, max, step, now).into_iter().map(|number| {
                        let pick = move |_: &mut Window, cx: &mut App| {
                            Self::set_option(info, id, Value::Number(number), cx);
                        };
                        Entry::choice(label(number), (now - number).abs() < step / 1000.0, Rc::new(pick))
                    });
                    let menu = Menu { title: Some(option.name.into()), entries: entries.collect(), ..Menu::default() };
                    Sheet::ask(menu, cx);
                };
                row(id, name, option.description, theme)
                    .child(value(label(now), theme))
                    .on_click(move |_, window, cx| offer(window, cx))
                    .into_any_element()
            }
            Kind::Secret { .. } => {
                let note = Some("Keys can't be saved on a phone yet.");
                row(id, name, note, theme).opacity(OFF).block_mouse_except_scroll().into_any_element()
            }
            Kind::Text { .. } => self.render_typed(info, option, None, theme, cx).into_any_element(),
            Kind::List { .. } => self.render_typed(info, option, Some(options), theme, cx).into_any_element(),
        }
    }

    // A text, or a list with what is in it already.
    fn render_typed(
        &self,
        info: &'static Info,
        option: &'static OptionInfo,
        list: Option<&Options>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = option.id;
        let entries = list.into_iter().flat_map(|options| options.list(info, id)).cloned().enumerate();
        let entries = entries.map(|(index, entry): (usize, Listed)| {
            let shown = SharedString::from(entry.name.as_ref().unwrap_or(&entry.text));
            let remove = icon_button("remove", Icon::Close, "Remove", 20.0, theme).on_click(move |_, _, cx| {
                Tools::change(info, |choices| choices.options.remove(info, id, &entry), cx);
                cx.refresh_windows();
            });
            div()
                .id((id, index))
                .pl(px(SIDE))
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_size(px(16.0)).child(shown))
                .child(remove)
        });
        let known = self.fields.all.iter().find(|field| ptr::eq(field.info, info) && field.option == id);
        let is_list = list.is_some();
        let field = known.map(|field| {
            let input = field.input.clone();
            div()
                .key_context(SUBMITS)
                .on_action(cx.listener(move |this, _: &Submit, window, cx| this.submit_typed(info, id, window, cx)))
                .px(px(SIDE))
                .py_2()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(around(40.0, 16.0)))
                        .px_4()
                        .rounded_full()
                        .bg(theme.chip)
                        .text_size(px(16.0))
                        .child(input.clone())
                        .child(menu_area(input)),
                )
                .when(is_list, |line| {
                    line.child(
                        wide_button("add", "Add", theme)
                            .on_click(cx.listener(move |this, _, window, cx| this.submit_typed(info, id, window, cx))),
                    )
                })
        });
        let small = |text: &'static str| {
            div().px(px(SIDE)).text_size(px(13.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text)
        };
        div()
            .id(id)
            .child(div().px(px(SIDE)).pt_3().text_size(px(16.0)).line_height(px(22.0)).child(option.name))
            .children(option.description.map(small))
            .children(entries.collect::<Vec<_>>())
            .children(field)
            .children(known.and_then(|field| field.problem).map(|problem| small(problem).pb_2()))
    }

    fn typed(&mut self, info: &'static Info, option: &str) -> Option<&mut Field> {
        self.fields.all.iter_mut().find(|field| ptr::eq(field.info, info) && field.option == option)
    }

    fn submit_typed(&mut self, info: &'static Info, option: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.typed(info, option) else { return };
        window.blur(cx);
        // A text saves itself.
        if !field.is_list {
            return;
        }
        let input = field.input.clone();
        let text = input.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let mut added = Added::Yes;
        Tools::change(info, |choices| added = choices.options.add(info, option, Listed { text, name: None }), cx);
        let problem = match added {
            Added::Yes => {
                input.update(cx, |input, cx| input.set_text("", cx));
                None
            }
            Added::WasThere => Some("Already there"),
            Added::IsFull => Some("The list is full"),
        };
        if let Some(field) = self.typed(info, option) {
            field.problem = problem;
        }
        cx.refresh_windows();
    }

    fn on_typed(&mut self, info: &'static Info, option: &'static str, cx: &mut Context<Self>) {
        let Some(field) = self.typed(info, option) else { return };
        field.problem = None;
        field.edits += 1;
        cx.notify();
        if field.is_list {
            return;
        }
        let edits = field.edits;
        let input = field.input.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVES_AFTER).await;
            // The page can be gone by now, with the last letters on it.
            let is_last = this.update(cx, |this, _| this.typed(info, option).is_none_or(|field| field.edits == edits));
            if is_last.unwrap_or(true) {
                cx.update(|cx| {
                    let text = input.read(cx).text().to_string();
                    // Of one that was removed, nothing is kept.
                    if UserExtensions::get(cx).all().iter().any(|extension| ptr::eq(extension.info, info)) {
                        Self::set_option(info, option, Value::Choice(text), cx);
                    }
                });
            }
        })
        .detach();
    }
}

impl Field {
    fn new(
        info: &'static Info,
        option: &'static str,
        hint: &'static str,
        is_list: bool,
        cx: &mut Context<SettingsPage>,
    ) -> Self {
        let keyboard = TextInputConfiguration {
            autocorrect: false,
            suggestions: false,
            autocapitalize: Autocapitalize::None,
            input_action: TextInputAction::Done,
        };
        let text = Tools::options(info, cx).text(info, option).to_owned();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(hint, cx).with_keyboard(keyboard);
            input.set_text(text, cx);
            input
        });
        let edited = cx.subscribe(&input, move |this, _, _: &Edited, cx| this.on_typed(info, option, cx));
        Self { info, option, is_list, input, problem: None, edits: 0, _edited: edited }
    }
}

// Every step, or fewer of them if there are too many. What it's set to is always among them.
fn numbers(min: f64, max: f64, step: f64, now: f64) -> Vec<f64> {
    let count = ((max - min) / step).floor();
    let stride = (count / MOST_STEPS).ceil().max(1.0) * step;
    let mut numbers = Vec::new();
    let mut place = 0.0;
    while place * stride <= max - min + step / 1000.0 {
        numbers.push(rounded(min + place * stride));
        place += 1.0;
    }
    if numbers.iter().all(|number| (number - now).abs() >= step / 1000.0) {
        numbers.push(now);
        numbers.sort_by(f64::total_cmp);
    }
    numbers
}

// Without what adding up steps leaves behind.
fn rounded(number: f64) -> f64 {
    (number * 1e6).round() / 1e6
}

fn about(extension: &UserExtension) -> SharedString {
    format!("{} by {}", extension.manifest.version, extension.manifest.author).into()
}

fn words(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .px(px(SIDE))
        .py_2()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .text_color(theme.text_secondary)
        .child(text.into())
}

fn ask_to_remove(id: &SharedString, name: &str, cx: &mut App) {
    let id = id.clone();
    let remove = move |_: &mut Window, cx: &mut App| {
        UserExtensions::of(cx).update(cx, |extensions, cx| extensions.remove(&id, cx));
    };
    let menu = Menu {
        title: Some(format!("Remove {name}?").into()),
        note: Some("Its settings and everything it has saved are deleted too.".into()),
        entries: vec![Entry::new(Icon::Delete, "Remove", Rc::new(remove))],
        ..Menu::default()
    };
    Sheet::ask(menu, cx);
}
