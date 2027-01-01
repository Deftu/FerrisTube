mod about;
mod backup;
mod buttons;
mod channel_speeds;
mod column;
mod devices;
mod downloads;
mod extension_page;
mod faults;
mod feel;
mod field;
mod general;
mod list;
mod numbers;
mod options;
mod pages;
mod playback;
mod rows;
mod screenshots;
mod search;
mod secret;
mod shortcuts;
mod target;
mod text;
mod toggles;
mod user_extensions;
mod voice;
mod your_data;

use ferristube_extension::{Info, Kind};
use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, FocusHandle, KeyDownEvent, KeystrokeEvent, ScrollHandle, Subscription, Window,
    div, px,
};

use self::devices::name_field;
use self::field::Field;
use self::list::List;
use self::pages::Page;
pub use self::rows::folder_label;
use self::search::Search;
use self::secret::Secret;
use self::target::Target;
use self::text::Text;
pub use self::user_extensions::OfferExtension;
use self::user_extensions::Opened;
use crate::autoscroll::Scroller;
use crate::backup::Backups;
use crate::confirm::Confirm;
use crate::devices::Devices;
use crate::downloads::DownloadList;
use crate::extensions::Extensions;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::guide::page_width;
use crate::icons::Icon;
use crate::motion::Entrance;
use crate::navigation::PageEvent;
use crate::scrollbar::page_scrollbar;
use crate::secrets::Secrets;
use crate::settings::Settings;
use crate::shortcut_editor::ShortcutEditor;
use crate::text_input::Edited;
use crate::theme::Theme;
use crate::tooltip::tooltip;
use crate::updates::Updates;
use crate::user_extensions::UserExtensions;
use crate::your_data::YourData;

const CONTENT: f32 = 840.0;
const MARGIN: f32 = 24.0;
const TWO_COLUMNS_FROM: f32 = 800.0;

pub struct SettingsPage {
    pages: Vec<Entry>,
    open: usize,
    is_narrow: bool,
    // In a narrow window either the list or a page is on screen.
    is_page_shown: bool,
    // Of the page that was picked in the list.
    entrance: Entrance,
    column_scroll: ScrollHandle,
    back_focus: FocusHandle,
    search: Search,
    secrets: Vec<Secret>,
    lists: Vec<List>,
    texts: Vec<Text>,
    // Of the extensions that the person installed, as far as their options have fields here.
    known_infos: Vec<&'static Info>,
    opened: Option<Opened>,
    shortcuts: Entity<ShortcutEditor>,
    target: Option<Target>,
    open_menu: Option<OptionId>,
    dragged: Option<OptionId>,
    confirm: Entity<Confirm>,
    device_name: Field,
    _subscriptions: [Subscription; 9],
}

struct Entry {
    page: Page,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

// The extension's id and the option's.
type OptionId = (&'static str, &'static str);

// Exists as long as the page is on screen.
struct Keys(#[expect(dead_code, reason = "dropping it stops listening")] Subscription);

impl EventEmitter<PageEvent> for SettingsPage {}

impl SettingsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let pages = Page::all(cx);
        let search = Search::new(&pages, cx);
        let infos = pages.iter().filter_map(|page| page.extension());
        let secrets = infos.flat_map(|info| {
            let secrets = info.options.iter().filter(|option| matches!(option.kind, Kind::Secret { .. }));
            secrets.map(|option| (info.id, option.id))
        });
        let secrets = secrets.map(|id| Secret::new(id, cx)).collect();
        let infos: Vec<_> = pages.iter().filter_map(|page| page.extension()).collect();
        let lists = infos.iter().flat_map(|info| List::all(info, cx)).collect();
        let texts = infos.into_iter().flat_map(|info| Text::all(info, cx)).collect();
        let backups = Backups::start(cx);
        let subscriptions = [
            cx.observe(&backups, |_, _, cx| cx.notify()),
            cx.subscribe(&backups, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&search.field.input, |this, _, _: &Edited, cx| this.update_search(cx)),
            // Some have a key or a button in the player too.
            cx.observe_global::<Extensions>(|this, cx| {
                this.lists.iter_mut().for_each(|list| list.refresh(cx));
                this.texts.iter().for_each(|text| text.refresh(cx));
                cx.notify();
            }),
            cx.observe_global::<Secrets>(|_, cx| cx.notify()),
            cx.observe(&UserExtensions::of(cx), |this, _, cx| this.follow_user_extensions(cx)),
            cx.observe(&Devices::of(cx), |this, _, cx| {
                if matches!(this.pages[this.open].page, Page::Devices) {
                    cx.notify();
                }
            }),
            // Only the version and the dot beside "About" are about it.
            cx.observe(&Updates::of(cx), |this, _, cx| {
                this.search.follow_updates(this.pages.iter().map(|entry| entry.page), cx);
                cx.notify();
            }),
            cx.observe(&DownloadList::of(cx), |this, _, cx| {
                if matches!(this.pages[this.open].page, Page::Downloads) {
                    cx.notify();
                }
            }),
        ];
        let entry = |page| Entry { page, focus: cx.focus_handle().tab_index(0), scroll: ScrollHandle::new() };
        Self {
            pages: pages.into_iter().map(entry).collect(),
            open: 0,
            is_narrow: false,
            is_page_shown: false,
            entrance: Entrance::default(),
            column_scroll: ScrollHandle::new(),
            back_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            search,
            secrets,
            lists,
            texts,
            known_infos: Vec::new(),
            opened: None,
            shortcuts: cx.new(ShortcutEditor::new),
            target: None,
            open_menu: None,
            dragged: None,
            confirm: cx.new(Confirm::new),
            device_name: name_field(cx),
            _subscriptions: subscriptions,
        }
    }

    pub fn scroller(&self) -> Option<Scroller> {
        let scroll = if self.has_page() { &self.pages[self.open].scroll } else { &self.column_scroll };
        Some(Scroller::Page(scroll.clone()))
    }

    pub fn show_setting(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(setting) = self.search.find(id) {
            self.jump(setting, window, cx);
        }
    }

    // Where everything about updates is on screen.
    pub fn is_at_about(&self) -> bool {
        self.has_page() && matches!(self.pages[self.open].page, Page::About)
    }

    fn has_column(&self) -> bool {
        !self.is_narrow || !self.is_page_shown
    }

    fn has_page(&self) -> bool {
        !self.is_narrow || self.is_page_shown
    }

    fn show(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.dragged.take().is_some() {
            cx.global::<Settings>().save(cx);
        }
        if self.open != page || !self.has_page() {
            self.entrance = Entrance::now();
        }
        self.open = page;
        if matches!(self.pages[page].page, Page::Devices) {
            Devices::of(cx).read(cx).look_for_all();
        }
        self.shortcuts.update(cx, ShortcutEditor::cancel);
        self.is_page_shown = true;
        self.close_menu(cx);
    }

    fn open_entry(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.show(page, cx);
        if self.is_narrow {
            window.focus(&self.back_focus, cx);
        }
    }

    fn move_to_entry(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.pages[page].focus, cx);
        self.column_scroll.scroll_to_item(page);
        if !self.is_narrow {
            self.show(page, cx);
        }
        cx.notify();
    }

    fn back_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_page_shown = false;
        self.entrance = Entrance::now();
        if self.search.is_active(cx) {
            self.search.field.focus(window, cx);
        } else {
            self.column_scroll.scroll_to_item(self.open);
            window.focus(&self.pages[self.open].focus, cx);
        }
        self.close_menu(cx);
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.open_menu = None;
        cx.notify();
    }

    fn update_search(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx);
        self.column_scroll.scroll_to_item(0);
        cx.notify();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search.field.clear(cx);
        self.update_search(cx);
    }

    fn on_keystroke(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control
            || modifiers.alt
            || modifiers.platform
            || Backups::of(cx).read(cx).is_open()
            || self.confirm.read(cx).is_open()
            || UserExtensions::get(cx).is_asking
            || YourData::of(cx).read(cx).is_open()
        {
            return;
        }
        match keystroke.key.as_str() {
            "tab" => {
                self.close_menu(cx);
                self.move_focus(modifiers.shift, window, cx);
            }
            "escape" if self.open_menu.is_some() => self.close_menu(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn move_focus(&self, is_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = || {
            let lists = self.lists.iter().map(|list| &list.field).chain(self.texts.iter().map(|text| &text.field));
            self.secrets.iter().map(|secret| &secret.field).chain(lists).chain([&self.device_name, &self.search.field])
        };
        fields().for_each(|field| field.before_tab(window, cx));
        if is_back {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        fields().for_each(|field| field.after_tab(window, cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let is_escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if is_escape && self.has_column() && self.search.is_active(cx) {
            self.clear_search(cx);
            cx.stop_propagation();
        }
    }

    fn render_header(&self, title: &'static str, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.chip;
        div()
            .flex_none()
            .px_3()
            .pt_3()
            .pb_1()
            .flex()
            .items_center()
            .gap_2()
            .child(
                focusable("settings-back", theme)
                    .track_focus(&self.back_focus)
                    .aria_label("Back")
                    .size(px(40.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .hover(move |style| style.bg(hover))
                    .tooltip(tooltip("Back"))
                    .child(Icon::Back.view(24.0, theme.text))
                    .on_click(cx.listener(|this, _, window, cx| this.back_to_list(window, cx))),
            )
            .child(render_title(title))
    }

    fn render_page(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let Entry { page, scroll, .. } = &self.pages[self.open];
        let content = match page {
            Page::General => self.render_general(theme, window, cx),
            Page::Playback => self.render_playback(theme, window, cx),
            Page::Feel => self.render_feel(theme, window, cx),
            Page::Downloads => self.render_downloads(theme, window, cx),
            Page::Devices => self.render_devices(theme, window, cx),
            Page::Shortcuts => self.render_shortcuts(theme, cx),
            Page::Extension(info) => self.render_extension(info, theme, window, cx),
            Page::UserExtensions => self.render_user_extensions(theme, window, cx),
            Page::About => self.render_about(theme, cx),
        };
        let content = div()
            .max_w(px(CONTENT + 2.0 * MARGIN))
            .px(px(MARGIN))
            .pt(px(if self.is_narrow { 4.0 } else { MARGIN }))
            .pb(px(48.0))
            .when(!self.is_narrow, |content| content.child(render_title(page.name())))
            .child(content);
        let content = content.opacity(self.entrance.follow(window, cx));
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(page.is_user_extensions(), |view| Self::with_drop(view, theme, cx))
            .child(
                div()
                    .id(("settings-page", self.open))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(content),
            )
            .children(page_scrollbar(&Scroller::Page(scroll.clone()), cx))
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        window.use_keyed_state("settings-keys", cx, move |_, cx| {
            Keys(cx.intercept_keystrokes(move |event, window, cx| {
                let _ = this.update(cx, |this, cx| this.on_keystroke(event, window, cx));
            }))
        });
        self.is_narrow = page_width(window, cx) < TWO_COLUMNS_FROM;
        let theme = cx.global::<Theme>();
        div()
            .size_full()
            .flex()
            .when(self.is_narrow, |page| page.flex_col())
            .text_size(px(14.0))
            .line_height(px(20.0))
            .on_key_down(cx.listener(Self::on_key))
            .when(self.has_column(), |page| {
                let column = self.render_column(theme, window, cx);
                page.child(column.opacity(if self.is_narrow { self.entrance.follow(window, cx) } else { 1.0 }))
            })
            .when(self.is_narrow && self.is_page_shown, |page| {
                page.child(self.render_header(self.pages[self.open].page.name(), theme, cx))
            })
            .when(self.has_page(), |page| page.child(self.render_page(theme, window, cx)))
            .child(Backups::of(cx))
            .child(YourData::of(cx))
            .child(self.confirm.clone())
    }
}

fn render_title(title: &'static str) -> Div {
    div().text_size(px(20.0)).line_height(px(32.0)).headline().child(title)
}
