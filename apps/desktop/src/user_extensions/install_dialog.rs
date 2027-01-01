use std::mem::replace;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferristube_backend::{Word, word};
use ferristube_wasm::{Package, Step};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Empty, FocusHandle, FontWeight, Image, ImageFormat, KeyDownEvent, ScrollHandle,
    SharedString, Task, Window, div, img, px,
};

use super::{Offer, UserExtensions, explain};
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::icons::Icon;
use crate::motion::Presence;
use crate::theme::Theme;

const WIDTH: f32 = 480.0;
const ICON: f32 = 56.0;
const UNCHECKED: &str = "FerrisTube hasn't checked this extension. It can't see your account or what you type.";
const DAMAGED: &str = "You already have an extension with this ID, but its files are damaged. FerrisTube can't tell \
    whether this is the same one. This one would get its saved data and keys. If you don't trust it, remove the \
    damaged one first.";
const HEARS_LESS: &str = "It won't be told about private videos any more, unless you allow that again.";
const NOTHING: &str = "It can only show cards and keep its own data.";

// Says what a file from somewhere would be allowed to do, and only installs it after a yes.
pub struct InstallDialog {
    presence: Presence,
    content: Content,
    scroll: ScrollHandle,
    cancel: FocusHandle,
    confirm: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    check: Option<Task<()>>,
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
    version: SharedString,
    author: SharedString,
    description: SharedString,
    // What it may do, and whether that is new in an update.
    permissions: Vec<(SharedString, bool)>,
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
            version: version.into(),
            author: format!("by {}", manifest.author).into(),
            description: manifest.description.clone().into(),
            permissions: permissions.collect(),
            warnings,
            answer,
            is_first: step == Step::Install,
            package,
        }
    }
}

impl InstallDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            content: Content::Checking(SharedString::default()),
            scroll: ScrollHandle::new(),
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
            back: None,
            check: None,
        }
    }

    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_shown() {
            self.back = window.focused(cx);
        }
        self.show(Content::Checking(file_name(&path)), cx);
        window.focus(&self.cancel, cx);
        let check = UserExtensions::get(cx).check(path);
        // Another file, or closing the window, drops the answer.
        self.check = Some(cx.spawn(async move |this, cx| {
            let offer = check.await;
            let _ = this.update(cx, |this, cx| {
                let content = match offer {
                    Ok(offer) => {
                        let stops_hearing = UserExtensions::get(cx).stops_hearing(&offer.package, cx);
                        let mut ready = Ready::from(offer);
                        ready.warnings.extend(stops_hearing.then(|| HEARS_LESS.into()));
                        Content::Ready(Box::new(ready))
                    }
                    Err(error) => {
                        log::warn!("the extension can't be installed: {error:#}");
                        Content::Refused(explain(&error).into())
                    }
                };
                this.show(content, cx);
            });
        }));
    }

    fn show(&mut self, content: Content, cx: &mut Context<Self>) {
        self.replace(content, cx);
        UserExtensions::of(cx).update(cx, |extensions, _| extensions.is_asking = true);
        self.scroll = ScrollHandle::new();
        self.presence.set(true);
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

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.check = None;
        self.presence.set(false);
        UserExtensions::of(cx).update(cx, |extensions, _| extensions.is_asking = false);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A second click while it closes installs nothing.
        if let Content::Ready(ready) = &self.content
            && self.presence.is_shown()
        {
            let package = ready.package.clone();
            UserExtensions::of(cx).update(cx, |extensions, cx| extensions.install(package, cx));
            self.close(window, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let both = [&self.cancel, &self.confirm];
        let stops = if matches!(self.content, Content::Ready(_)) { &both[..] } else { &both[..1] };
        if matches!(frame_key(event, stops, window, cx), Some(FrameKey::Close)) {
            self.close(window, cx);
        }
        // Nothing behind it hears a key.
        cx.stop_propagation();
    }
}

impl Render for InstallDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else {
            // The package and its picture aren't needed any more.
            if matches!(self.content, Content::Ready(_)) {
                self.replace(Content::Checking(SharedString::default()), cx);
            }
            return Empty.into_any_element();
        };
        let theme = cx.global::<Theme>();
        let label = match &self.content {
            Content::Ready(ready) if !ready.is_first => "Not now".into(),
            Content::Checking(_) | Content::Ready(_) => word(Word::Cancel, cx),
            Content::Refused(_) => word(Word::Close, cx),
        };
        let cancel = dialog_button("cancel-install", label, theme)
            .track_focus(&self.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let mut buttons = vec![cancel];
        let (title, body) = match &self.content {
            Content::Checking(file) => ("Checking the extension".into(), text(file.clone(), theme)),
            Content::Refused(reason) => ("This extension can't be installed".into(), text(reason.clone(), theme)),
            Content::Ready(ready) => {
                let confirm = dialog_button("install", ready.answer, theme)
                    .track_focus(&self.confirm)
                    .text_color(theme.link)
                    .on_click(cx.listener(|this, _, window, cx| this.install(window, cx)));
                buttons.push(confirm);
                (ready.title.clone(), ready.view(theme))
            }
        };
        let this = cx.weak_entity();
        let dialog = Dialog { look, width: WIDTH, title, body, buttons };
        let dialog = dialog.view_scrolled(Some(&self.scroll), theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

impl Ready {
    fn view(&self, theme: &Theme) -> AnyElement {
        let quiet = |text: SharedString| div().text_color(theme.text_secondary).child(text);
        let head = div()
            .flex()
            .items_center()
            .gap_4()
            .child(img(self.icon.clone()).flex_none().size(px(ICON)).rounded(px(8.0)))
            .child(
                div()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(self.version.clone()))
                    .child(quiet(self.author.clone())),
            );
        let permissions = self.permissions.iter().map(|(line, is_new)| permission(line, *is_new, theme));
        let can = if self.permissions.is_empty() {
            div().child(NOTHING)
        } else {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::MEDIUM).child("This extension:"))
                .children(permissions)
        };
        let warnings = self.warnings.iter().map(|line| {
            div()
                .p_3()
                .flex()
                .gap_3()
                .rounded(px(12.0))
                .bg(theme.link.opacity(0.13))
                .child(Icon::Info.view(20.0, theme.text).flex_none())
                .child(div().flex_1().min_w_0().child(line.clone()))
        });
        div()
            .pt_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(head)
            .child(div().child(self.description.clone()))
            .child(can)
            .children(warnings)
            .child(quiet(UNCHECKED.into()))
            .into_any_element()
    }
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
        .child(div().min_w_0().child(line.clone()))
        .children(mark)
}

fn text(text: SharedString, theme: &Theme) -> AnyElement {
    div().pt_2().text_color(theme.text_secondary).child(text).into_any_element()
}

fn file_name(path: &Path) -> SharedString {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default().into()
}
