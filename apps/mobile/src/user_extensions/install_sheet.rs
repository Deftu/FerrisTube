use std::cell::Cell;
use std::fs::remove_file;
use std::mem::replace;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use ferristube_backend::{Word, word};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Theme, black};
use ferristube_wasm::{Package, Step};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, Image, ImageFormat, Move, Pixels, Role, ScrollHandle,
    SharedString, Stateful, Window, canvas, div, img, moved, point, px,
};

use super::{Offer, UserExtensions, explain, lacks};
use crate::Phone;
use crate::letters::Grows;
use crate::motion::{FALL, FALL_CURVE, RISE, RISE_CURVE, SHEET, Spring};
use crate::over::{Over, Pulled};
use crate::press::Touchable;
use crate::readers::said;
use crate::sheet::Guard;
use crate::slide_up::{OUT, follow, is_up};
use crate::touch::{Finger, Pull};

// As the sheet with the menus has them.
const HANDLE: f32 = 24.0;
const HANDLE_BAR: (f32, f32) = (40.0, 4.0);
const MARGIN: f32 = 8.0;
const WIDEST: f32 = 480.0;
const RADIUS: f32 = 12.0;
const SIDE: f32 = 16.0;
const SHADE: f32 = 0.75;
const LET_GO: f32 = 0.3;
const THROW: f32 = 500.0;
const LEANS: f32 = 0.15;
// Of the screen's height. What doesn't fit scrolls above the buttons.
const TALLEST: f32 = 0.85;
const ICON: f32 = 48.0;
const BUTTON: f32 = 40.0;

const UNCHECKED: &str = "FerrisTube hasn't checked this extension. It can't see your account or what you type.";
const DAMAGED: &str = "You already have an extension with this ID, but its files are damaged. FerrisTube can't tell \
                       whether this is the same one. This one would get its saved data. If you don't trust it, remove \
                       the damaged one first.";
const HEARS_LESS: &str = "It won't be told about private videos any more, unless you allow that again.";
const NOTHING: &str = "It can only show cards and keep its own data.";

// Says what a file from somewhere would be allowed to do, and only installs it after a yes.
pub struct InstallSheet {
    content: Content,
    // 0 is out of sight, 1 is up.
    place: Spring,
    is_open: bool,
    guard: Guard,
    held: f32,
    finger: Finger,
    over: Over,
    scroll: ScrollHandle,
    height: Rc<Cell<Pixels>>,
    // Counts what was shown, so that a late answer to an earlier file changes nothing.
    asked: usize,
}

enum Content {
    Checking(SharedString),
    Refused(SharedString),
    Ready(Box<Ready>),
}

struct Ready {
    package: Package,
    icon: Arc<Image>,
    title: SharedString,
    // With the version.
    author: SharedString,
    description: SharedString,
    // What it may do, and whether that is new in an update.
    permissions: Vec<(SharedString, bool)>,
    lacks: Vec<SharedString>,
    // What the person has to know besides.
    warnings: Vec<SharedString>,
    answer: &'static str,
    is_first: bool,
}

impl From<Offer> for Ready {
    fn from(Offer { package, step }: Offer) -> Self {
        let manifest = &package.manifest;
        let (name, version) = (&manifest.name, &manifest.version);
        let (title, answer) = match &step {
            Step::Install | Step::Repair => (format!("Install {name}?"), "Install"),
            Step::Update { .. } => (format!("Update {name}?"), "Update"),
            Step::Reinstall { .. } => (format!("Install {name} again?"), "Install"),
            Step::GoBack { .. } => (format!("Go back to an older {name}?"), "Go back"),
        };
        let mut warnings: Vec<SharedString> = Vec::new();
        if step == Step::Repair {
            warnings.push(DAMAGED.into());
        }
        let (new, author_was) = match &step {
            Step::Install | Step::Repair => (None, None),
            Step::Update { new, author_was, .. }
            | Step::Reinstall { new, author_was }
            | Step::GoBack { new, author_was, .. } => (Some(new.in_words()), author_was.as_ref()),
        };
        if let Some(author) = author_was {
            let now = &manifest.author;
            warnings.push(format!("The one you have says it's by {author}. This one says it's by {now}.").into());
        }
        warnings.extend(manifest.permissions.notes().map(Into::into));
        let version = match &step {
            Step::Update { from, .. } | Step::GoBack { from, .. } => format!("{from} to {version}"),
            Step::Install | Step::Repair | Step::Reinstall { .. } => format!("Version {version}"),
        };
        let permissions = manifest.permissions.in_words().into_iter().map(|line| {
            let is_new = new.as_ref().is_some_and(|new| new.contains(&line));
            (line.into(), is_new)
        });
        Self {
            icon: Arc::new(Image::from_bytes(ImageFormat::Png, package.icon.to_vec())),
            title: title.into(),
            author: format!("{version}, by {}", manifest.author).into(),
            description: manifest.description.clone().into(),
            permissions: permissions.collect(),
            lacks: lacks(manifest).into_iter().map(Into::into).collect(),
            warnings,
            answer,
            is_first: step == Step::Install,
            package,
        }
    }
}

impl InstallSheet {
    pub fn new() -> Self {
        Self {
            content: Content::Checking(SharedString::default()),
            place: Spring::at(0.0),
            is_open: false,
            guard: Guard::default(),
            held: 1.0,
            finger: Finger::default(),
            over: Over::default(),
            scroll: ScrollHandle::new(),
            height: Rc::default(),
            asked: 0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.show(Content::Checking(file_name(&path)), cx);
        let asked = self.asked;
        let offer = UserExtensions::get(cx).check(path.clone());
        // Only a copy of the app's own, which nobody needs any more once it's read, also if the sheet has closed by then.
        let is_copy = path.starts_with(cx.global::<Phone>().folders.cache.join("received"));
        cx.spawn(async move |this, cx| {
            let offer = offer.await;
            if is_copy {
                cx.background_spawn(async move { remove_file(path) }).detach();
            }
            let _ = this.update(cx, |this, cx| {
                if this.is_open && this.asked == asked {
                    this.answer(offer, cx);
                }
            });
        })
        .detach();
    }

    fn answer(&mut self, offer: Result<Offer>, cx: &mut Context<Self>) {
        let content = match offer {
            Ok(offer) => {
                let hears_less = UserExtensions::get(cx).stops_hearing(&offer.package, cx);
                let mut ready = Ready::from(offer);
                ready.warnings.extend(hears_less.then(|| HEARS_LESS.into()));
                Content::Ready(Box::new(ready))
            }
            Err(error) => {
                log::warn!("the extension can't be installed: {error:#}");
                Content::Refused(explain(&error).into())
            }
        };
        self.show(content, cx);
    }

    // For a file that never got as far as being read.
    pub fn refuse(&mut self, reason: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.show(Content::Refused(reason.into()), cx);
    }

    fn show(&mut self, content: Content, cx: &mut Context<Self>) {
        self.replace(content, cx);
        self.asked += 1;
        self.scroll = ScrollHandle::new();
        self.guard.begin();
        if !self.is_open {
            self.is_open = true;
            self.place.glide(1.0, RISE, RISE_CURVE, cx);
        }
        cx.notify();
    }

    // GPUI keeps an unpacked picture until it's told that nobody needs it any more.
    fn replace(&mut self, content: Content, cx: &mut App) {
        if let Content::Ready(ready) = &content {
            ready.icon.claim_asset(cx);
        }
        if let Content::Ready(old) = replace(&mut self.content, content) {
            old.icon.release_asset(cx);
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.place.glide(0.0, FALL, FALL_CURVE, cx);
        cx.notify();
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.place = Spring::at(1.0 - LEANS * share);
        cx.notify();
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        if let Content::Ready(ready) = &self.content {
            let package = ready.package.clone();
            UserExtensions::of(cx).update(cx, |extensions, cx| extensions.install(package, cx));
            self.close(cx);
        }
    }

    fn pull(&mut self, way: Pixels) {
        self.place = Spring::at((self.held - way / self.height.get().max(px(1.0))).clamp(0.0, 1.0));
    }

    fn let_go(&mut self, speed: f32, cx: &App) {
        let is_thrown = speed.abs() > THROW;
        self.is_open = if is_thrown { speed < 0.0 } else { self.place.value() > 1.0 - LET_GO };
        let speed = -speed / f32::from(self.height.get()).max(1.0);
        self.place.throw(if self.is_open { 1.0 } else { 0.0 }, speed, SHEET, cx);
    }

    fn on_pull(&mut self, pull: Pull, cx: &App) {
        match pull {
            Pull::Down | Pull::Tap(_) | Pull::Lost => {}
            Pull::Start(_) => self.held = self.place.value(),
            Pull::Move(way) => self.pull(way.y),
            Pull::End { speed, .. } => self.let_go(speed.y, cx),
        }
    }

    fn on_over(&mut self, pulled: Pulled, cx: &App) {
        self.held = 1.0;
        match pulled {
            Pulled::Move(way) => self.pull(way),
            Pulled::End { speed } => self.let_go(speed, cx),
        }
    }

    // It still shows while it goes away, and a finger that is too fast meant what was there before.
    fn means(&mut self, event: &ClickEvent) -> bool {
        self.is_open && self.guard.takes(event.position())
    }

    fn render_buttons(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (cancel, answer) = match &self.content {
            Content::Checking(_) => (word(Word::Cancel, cx), None),
            Content::Refused(_) => (word(Word::Close, cx), None),
            Content::Ready(ready) => {
                let cancel = if ready.is_first { word(Word::Cancel, cx) } else { "Not now".into() };
                (cancel, Some(ready.answer))
            }
        };
        let cancel = button("cancel-install", cancel).bg(theme.chip).lights_up(theme).on_click(cx.listener(
            |this, event, _, cx| {
                if this.means(event) {
                    this.close(cx);
                }
            },
        ));
        let answer = answer.map(|answer| {
            button("install", answer)
                .bg(theme.inverse)
                .text_color(theme.inverse_text)
                .lights_up_in(theme.inverse_text)
                .on_click(cx.listener(|this, event, _, cx| {
                    if this.means(event) {
                        this.install(cx);
                    }
                }))
        });
        div().flex_none().p(px(SIDE)).flex().gap_2().child(cancel).children(answer)
    }

    fn render_card(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (puller, over) = (cx.weak_entity(), cx.weak_entity());
        let (width, height) = HANDLE_BAR;
        let handle = div()
            .relative()
            .flex_none()
            .h(px(HANDLE))
            .flex()
            .items_center()
            .justify_center()
            .child(div().w(px(width)).h(px(height)).rounded_full().bg(theme.outline))
            .child(self.finger.area(move |pull, window, cx| {
                let _ = puller.update(cx, |this, cx| {
                    this.on_pull(pull, cx);
                    follow(pull.is_moving(), window, cx);
                });
            }));
        let area = self.over.area(is_up(&self.scroll), move |pulled, window, cx| {
            let _ = over.update(cx, |this, cx| {
                this.on_over(pulled, cx);
                follow(matches!(pulled, Pulled::Move(_)), window, cx);
            });
        });
        let body = match &self.content {
            Content::Checking(file) => message("Checking the extension", file.clone(), theme),
            Content::Refused(reason) => message("This extension can't be installed", reason.clone(), theme),
            Content::Ready(ready) => ready.view(theme),
        };
        div()
            .occlude()
            .overflow_hidden()
            .rounded(px(RADIUS))
            .bg(theme.menu)
            .flex()
            .flex_col()
            .child(handle)
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("install-text")
                            .min_h_0()
                            .px(px(SIDE))
                            .overflow_y_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&self.scroll)
                            .child(body),
                    )
                    .child(area),
            )
            .child(self.render_buttons(theme, cx))
    }
}

impl Render for InstallSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        if !self.is_open && !(self.place.is_running() && self.place.value() > OUT) {
            // The package and its picture aren't needed any more.
            if matches!(self.content, Content::Ready(_)) {
                self.replace(Content::Checking(SharedString::default()), cx);
            }
            return page;
        }
        self.guard.on_drawn();
        let theme = cx.global::<Theme>().clone();
        let shown = self.place.follow(window).clamp(0.0, 1.0);
        let (safe, space) = (window.insets().safe_area, window.viewport_size());
        let width = (space.width - safe.left - safe.right - px(2.0 * MARGIN)).min(px(WIDEST));
        let bottom = safe.bottom + px(MARGIN);
        let known = self.height.clone();
        let whole = if known.get() > px(0.0) { known.get() } else { space.height * TALLEST };
        let below = Move {
            shift: point(px(0.0), (whole + bottom) * (1.0 - shown)),
            opacity: self.place.solid(),
            ..Move::default()
        };
        let card = self
            .render_card(&theme, cx)
            .absolute()
            .left((space.width - width) / 2.0)
            .bottom(bottom)
            .w(width)
            .max_h((space.height - safe.top) * TALLEST)
            .child(canvas(move |bounds, _, _| known.set(bounds.size.height), |_, (), _, _| {}).absolute().size_full());
        page.child(
            div()
                .id("install-shade")
                .role(Role::Button)
                .aria_label(word(Word::Close, cx))
                .absolute()
                .inset_0()
                .occlude()
                .bg(black(SHADE * shown))
                .on_click(cx.listener(|this, event, _, cx| {
                    if this.means(event) {
                        this.close(cx);
                    }
                })),
        )
        .child(moved(card, below))
    }
}

impl Ready {
    fn view(&self, theme: &Theme) -> AnyElement {
        let quiet = |text: SharedString| said(Role::Paragraph, text).text_color(theme.text_secondary);
        let head = div()
            .flex()
            .items_center()
            .gap_3()
            .child(img(self.icon.clone()).flex_none().size(px(ICON)).rounded(px(8.0)))
            .child(div().flex_1().min_w_0().child(title(self.title.clone())).child(quiet(self.author.clone())));
        let permissions = self.permissions.iter().map(|(line, is_new)| permission(line, *is_new, theme));
        let can = if self.permissions.is_empty() {
            div().child(said(Role::Paragraph, NOTHING.into()))
        } else {
            div().flex().flex_col().gap_2().child(strong("This extension:")).children(permissions)
        };
        let lacks = self.lacks.iter().map(|line| warning(line, theme));
        let warnings = self.warnings.iter().map(|line| warning(line, theme));
        lines()
            .child(head)
            .child(said(Role::Paragraph, self.description.clone()))
            .child(can)
            .children(lacks)
            .children(warnings)
            .child(quiet(UNCHECKED.into()))
            .into_any_element()
    }
}

fn lines() -> Div {
    div().w_full().pt_1().flex().flex_col().gap_4().text_size(px(14.0)).line_height(px(20.0))
}

fn message(name: &'static str, text: SharedString, theme: &Theme) -> AnyElement {
    lines()
        .child(title(name.into()))
        .child(said(Role::Paragraph, text).text_color(theme.text_secondary))
        .into_any_element()
}

fn title(text: SharedString) -> Stateful<Div> {
    said(Role::Heading, text).text_size(px(18.0)).line_height(px(24.0)).font_weight(FontWeight::BOLD)
}

fn strong(text: &'static str) -> Stateful<Div> {
    said(Role::Paragraph, text.into()).font_weight(FontWeight::MEDIUM)
}

fn warning(line: &SharedString, theme: &Theme) -> Div {
    div()
        .p_3()
        .flex()
        .gap_3()
        .rounded(px(RADIUS))
        .bg(theme.chip)
        .child(Icon::Info.view(20.0, theme.text).flex_none())
        .child(said(Role::Paragraph, line.clone()).flex_1().min_w_0())
}

fn permission(line: &SharedString, is_new: bool, theme: &Theme) -> Div {
    let mark = is_new.then(|| {
        div()
            .flex_none()
            .px_2()
            .rounded_full()
            .bg(theme.link)
            .text_color(theme.background)
            .text_size(px(12.0))
            .line_height(px(18.0))
            .font_weight(FontWeight::MEDIUM)
            .child("New")
    });
    div()
        .flex()
        .items_start()
        .gap_3()
        .child(Icon::Check.view(20.0, theme.text).flex_none())
        .child(
            said(Role::Paragraph, line.clone())
                .when(is_new, |words| words.aria_label(format!("{line}. New in this version")))
                .flex_1()
                .min_w_0(),
        )
        .children(mark)
}

fn button(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_1()
        .tall(BUTTON)
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

fn file_name(path: &Path) -> SharedString {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default().into()
}
