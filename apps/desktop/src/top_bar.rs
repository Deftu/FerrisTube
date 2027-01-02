use ferristube_backend::{Word, word};
use ferristube_gpui_sys::{MovesWindow, buttons_left, buttons_right, window_buttons};
use ferristube_streamer::Cover;
use ferristube_tidy::Part;
use ferristube_voice_sys::is_supported as can_listen;
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Direction, Div, Entity, FontWeight, ImageSource, MouseButton, Pixels, Point, SharedString,
    Stateful, StyleRefinement, Window, div, px, rgb,
};

use crate::account_menu::render_photo;
use crate::buttons::{pill, round};
use crate::downloads_button::DownloadsButton;
use crate::extensions::hides;
use crate::form::{focusable, reachable};
use crate::icons::Icon;
use crate::on_top::{is_on_top, set_on_top};
use crate::search_field::SearchField;
use crate::settings::Settings;
use crate::streamer::{Streamer, covers};
use crate::theme::{BRAND, Theme, white};
use crate::tooltip::tooltip;
use crate::watch_page::{Shade, TOP_BAR};
use crate::way::{Way, room};

const GAP: f32 = 8.0;
// With the button for the guide and the space around both.
const LOGO_WIDTH: f32 = 204.0;
// Without the name.
const SMALL_LOGO_WIDTH: f32 = 100.0;
// Only the button for the guide.
const NO_LOGO_WIDTH: f32 = 56.0;
const FIELD_WIDTH: f32 = 632.0;
const MIN_FIELD_WIDTH: f32 = 240.0;
const ACCOUNT_SIZE: f32 = 40.0;
const PHOTO: f32 = 32.0;
const SIGN_IN_WIDTH: f32 = 106.0;
const SIGN_IN_TEXT: f32 = 14.0;
// Of its icon, and the space beside both.
const AROUND_SIGN_IN: f32 = 58.0;
pub const BUTTON: f32 = 40.0;
const CREATE_WIDTH: f32 = 108.0;
const VOICE_GAP: f32 = 12.0;
// Says that Streamer mode is on.
const SIGN: f32 = 32.0;
// The badge says "9+" from ten on.
const MAX_COUNT: u32 = 9;
// What the dot says to those who don't see it.
pub const UPDATE: &str = "An update is available.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Logo {
    Full,
    Icon,
    Gone,
}

// What gives way first, until the search field has its smallest width: the logo's name, then words, then "Create", which
// a menu has too, then the button that loads the page again, the microphone and the one that goes forward. The guide
// leads home as well as the logo does, so that goes before the way back.
const STEPS: [(Logo, Size, bool, usize); 8] = [
    (Logo::Full, Size::Full, true, 3),
    (Logo::Icon, Size::Full, true, 3),
    (Logo::Icon, Size::Icon, true, 3),
    (Logo::Icon, Size::Gone, true, 3),
    (Logo::Icon, Size::Gone, true, 2),
    (Logo::Icon, Size::Gone, false, 2),
    (Logo::Icon, Size::Gone, false, 1),
    (Logo::Gone, Size::Gone, false, 1),
];

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub enum AccountState {
    SignedOut,
    SigningIn,
    SignedIn(Option<ImageSource>),
}

pub struct TopBar {
    pub field: Entity<SearchField>,
    pub way: Entity<Way>,
    pub account: AccountState,
    // How many notifications are new.
    pub unseen: u32,
    pub downloads: Entity<DownloadsButton>,
    pub is_at_settings: bool,
    pub has_update: bool,
    // Only for someone who is signed in.
    pub on_create: OnClick,
    pub on_settings: OnClick,
    pub on_voice: OnClick,
    pub shade: Shade,
}

// Of a button that also has a word: "Create", or "Sign in", which is never gone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Full,
    Icon,
    Gone,
}

// What there is room for.
struct Fit {
    logo: Logo,
    // How many of the buttons for the way back, forward and for loading again.
    way: usize,
    size: Size,
    // How much both sides need.
    left: f32,
    right: f32,
    // Of the microphone, and nothing without one.
    voice: f32,
}

impl Fit {
    fn of(is_signed_in: bool, window: &Window, cx: &App) -> Self {
        let width = f32::from(window.viewport_size().width);
        let has_create = is_signed_in && !hides(Part::CreateButton, cx);
        let button_width = if has_button(is_signed_in, cx) { GAP + BUTTON } else { 0.0 };
        let pin_width = if is_on_top(cx) { BUTTON + GAP } else { 0.0 };
        let sign_width = pin_width + if cx.global::<Streamer>().is_on() { SIGN + GAP } else { 0.0 };
        let can_have_voice = can_listen() && !hides(Part::VoiceButton, cx);
        let fit = |(logo, size, has_voice, way)| {
            let logo_width = match logo {
                Logo::Full => LOGO_WIDTH,
                Logo::Icon => SMALL_LOGO_WIDTH,
                Logo::Gone => NO_LOGO_WIDTH,
            };
            let left = buttons_start(window, cx) + logo_width + GAP + room(way);
            let account_width = if is_signed_in { ACCOUNT_SIZE } else { sign_in_width(size, window, cx) };
            let create_width = match size {
                Size::Full if has_create => CREATE_WIDTH + GAP,
                Size::Icon if has_create => BUTTON + GAP,
                _ => 0.0,
            };
            let right = account_right(window, cx) + sign_width + account_width + button_width + create_width;
            let voice = if has_voice && can_have_voice { VOICE_GAP + BUTTON } else { 0.0 };
            Self { logo, way, size, left, right, voice }
        };
        let [.., smallest] = STEPS;
        let has_room = |fit: &Self| room_for_field(width - fit.voice, fit.left, fit.right) >= 0.0;
        STEPS.into_iter().map(fit).find(has_room).unwrap_or_else(|| fit(smallest))
    }
}

// What the system's own buttons take where the bar starts, and where it ends. They never change sides.
fn buttons_start(window: &Window, cx: &App) -> f32 {
    if cx.direction().is_rtl() { buttons_right(window) } else { buttons_left(window) }
}

fn buttons_end(window: &Window, cx: &App) -> f32 {
    if cx.direction().is_rtl() { buttons_left(window) } else { buttons_right(window) }
}

// Whether the mouse is over the button for the guide, or as close to it as only the guide would be.
pub fn is_at_guide_button(mouse: Point<Pixels>, width: f32, window: &Window, cx: &App) -> bool {
    let is_rtl = cx.direction().is_rtl();
    let x = if is_rtl { window.viewport_size().width - mouse.x } else { mouse.x };
    mouse.y < px(TOP_BAR) && x < px(width + if is_rtl { buttons_start(window, cx) } else { 0.0 })
}

pub fn downloads_right(window: &Window, cx: &App) -> f32 {
    buttons_end(window, cx) + GAP + BUTTON + GAP
}

pub fn account_right(window: &Window, cx: &App) -> f32 {
    downloads_right(window, cx) + if hides(Part::DownloadsButton, cx) { 0.0 } else { BUTTON + GAP }
}

// Of the three dots, which are there when nobody is signed in.
pub fn more_right(window: &Window, cx: &App) -> f32 {
    account_right(window, cx) + sign_in_width(Fit::of(false, window, cx).size, window, cx) + GAP
}

// Of the buttons for the way back, forward and for loading again.
pub fn way_count(is_signed_in: bool, window: &Window, cx: &App) -> usize {
    Fit::of(is_signed_in, window, cx).way
}

// Whether "Create" had to leave the bar, for someone who is signed in.
pub fn lacks_create(window: &Window, cx: &App) -> bool {
    !hides(Part::CreateButton, cx) && Fit::of(true, window, cx).size == Size::Gone
}

// Some languages need more letters for it.
fn sign_in_width(size: Size, window: &Window, cx: &App) -> f32 {
    if size != Size::Full {
        return ACCOUNT_SIZE;
    }
    let label = word(Word::SignIn, cx);
    let mut style = window.text_style();
    style.font_family = cx.global::<Theme>().font.clone();
    style.font_weight = FontWeight::MEDIUM;
    let run = style.to_run(label.len());
    let line = window.text_system().shape_line(label, px(SIGN_IN_TEXT), &[run], None);
    SIGN_IN_WIDTH.max(f32::from(line.width()).ceil() + AROUND_SIGN_IN)
}

// The bell when signed in, the three dots when not.
fn has_button(is_signed_in: bool, cx: &App) -> bool {
    !is_signed_in || !hides(Part::Bell, cx)
}

pub fn top_bar(
    TopBar {
        field,
        way,
        account,
        unseen,
        downloads,
        is_at_settings,
        has_update,
        on_create,
        on_settings,
        on_voice,
        shade,
    }: TopBar,
    on_guide: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_logo: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    // The bell when signed in, the three dots when not.
    on_button: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_account: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.global::<Theme>();
    let guide_hover = theme.chip;
    let is_signed_in = matches!(account, AccountState::SignedIn(_));
    let has_button = has_button(is_signed_in, cx);
    let unseen = if hides(Part::BellCount, cx) || covers(Cover::Notifications, cx) { 0 } else { unseen };
    let is_streaming = cx.global::<Streamer>().is_on();
    let has_downloads = !hides(Part::DownloadsButton, cx);
    let Fit { logo, size, left, right, voice, .. } = Fit::of(is_signed_in, window, cx);
    let width = f32::from(window.viewport_size().width) - voice;
    let has_word = size == Size::Full;
    let sign_in = has_word.then(|| sign_in_width(size, window, cx));
    let has_create = is_signed_in && size != Size::Gone && !hides(Part::CreateButton, cx);
    let is_rtl = cx.direction().is_rtl();
    let mut buttons = window_buttons(theme.text, window, cx);
    let buttons_first = buttons.take_if(|_| is_rtl);
    // Everything clickable occludes the bar, because the window can be dragged wherever the bar is hit.
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(GAP))
        .h(px(TOP_BAR))
        .moves_window()
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(side(left, right, width)))
                .pl(px(buttons_start(window, cx) + 16.0))
                .items_center()
                .gap(px(GAP))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_4()
                        .child(
                            reachable(shade.soft(div()).id("guide-button"), theme.text)
                                .occlude()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(40.0))
                                .rounded_full()
                                .cursor_pointer()
                                .hover(move |style| style.bg(guide_hover))
                                .child(Icon::Menu.view(24.0, theme.text))
                                .on_click(on_guide),
                        )
                        .when(logo != Logo::Gone, |side| {
                            side.child(
                                reachable(shade.soft(div()).id("logo"), theme.text)
                                    .rounded(px(8.0))
                                    .occlude()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(cx.global::<Settings>().app_icon.view(28.0))
                                    .when(logo == Logo::Full, |logo| logo.child("FerrisTube"))
                                    .on_click(on_logo),
                            )
                        }),
                )
                // Beside the field, as in a browser.
                .child(shade.soft(div()).occlude().rounded_full().ml_auto().child(way)),
        )
        .child(
            shade
                .soft(div())
                .occlude()
                .flex()
                .flex_1()
                .max_w(px(FIELD_WIDTH + voice))
                .child(div().flex().flex_1().min_w_0().child(field))
                .when(voice > 0.0, |middle| middle.child(voice_button(theme, cx).ml(px(VOICE_GAP)).on_click(on_voice))),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(side(right, left, width)))
                .h_full()
                .items_center()
                .justify_end()
                .when(is_on_top(cx), |side| side.child(shade.soft(pin_button(theme)).occlude().mr(px(GAP))))
                .when(is_streaming, |side| side.child(shade.soft(streamer_sign(theme)).occlude().mr(px(GAP))))
                .when(has_create, |side| {
                    let button = create_button(has_word, theme);
                    side.child(shade.flat(button).occlude().mr(px(GAP)).on_click(on_create))
                })
                .when(has_button, |side| {
                    let button = if is_signed_in { bell_button(unseen, theme) } else { more_button(theme) };
                    side.child(shade.soft(button).rounded_full().occlude().mr(px(GAP)).on_click(on_button))
                })
                .child(
                    shade.flat(account_button(account, sign_in, theme, cx)).occlude().mr(px(GAP)).on_click(on_account),
                )
                .when(has_downloads, |side| {
                    let button = downloads.cached(StyleRefinement::default().size(px(BUTTON)));
                    side.child(shade.soft(div()).rounded_full().occlude().mr(px(GAP)).child(button))
                })
                .child(
                    shade
                        .soft(settings_button(is_at_settings, has_update, theme, cx))
                        .rounded_full()
                        .occlude()
                        .mr(px(GAP))
                        .on_click(on_settings),
                )
                .child(shade.soft(div()).w(px(buttons_end(window, cx))).h_full().children(buttons)),
        )
        .when_some(buttons_first, |bar, buttons| {
            let place = shade.soft(div()).absolute().top_0().left_0().h_full().direction(Direction::LeftToRight);
            bar.relative().child(place.child(buttons))
        })
}

// What is left once the field has its smallest width.
fn room_for_field(width: f32, left: f32, right: f32) -> f32 {
    width - left - right - 2.0 * GAP - MIN_FIELD_WIDTH
}

// Both sides are equally wide while there is room, which keeps the field in the middle of the window.
fn side(own: f32, other: f32, width: f32) -> f32 {
    (own + room_for_field(width, own, other)).clamp(own, own.max(other))
}

pub fn round_button(id: &'static str, icon: Icon, name: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    focusable(id, theme)
        .relative()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |style| style.bg(hover))
        .tooltip(tooltip(name))
        .child(icon.view(24.0, theme.text))
}

// Says why the window stays above the others, and ends it.
fn pin_button(theme: &Theme) -> Stateful<Div> {
    round_button("on-top", Icon::Pin, "The window stays on top. Click to turn that off.", theme)
        .rounded_full()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(|_, window, cx| set_on_top(false, window, cx))
}

fn streamer_sign(theme: &Theme) -> Stateful<Div> {
    div()
        .id("streamer-sign")
        .size(px(SIGN))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .tooltip(tooltip("Streamer mode is on"))
        .child(Icon::Streamer.view(24.0, theme.link))
}

fn create_button(has_word: bool, theme: &Theme) -> Stateful<Div> {
    let width = if has_word { CREATE_WIDTH } else { BUTTON };
    pill("create", theme)
        .w(px(width))
        .px_0()
        .justify_center()
        .aria_label("Create")
        .when(!has_word, |button| button.tooltip(tooltip("Create")))
        // The keys go on working for the page after a click.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(Icon::Add.view(24.0, theme.text))
        .when(has_word, |button| button.child("Create"))
}

fn voice_button(theme: &Theme, cx: &App) -> Stateful<Div> {
    round("voice-search", Icon::Microphone, word(Word::VoiceSearch, cx), theme)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

fn more_button(theme: &Theme) -> Stateful<Div> {
    round_button("more", Icon::More, "More", theme)
        // The keys go on working for the page after a click.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

fn settings_button(is_selected: bool, has_update: bool, theme: &Theme, cx: &App) -> Stateful<Div> {
    let icon = if is_selected { Icon::Settings } else { Icon::SettingsOutline };
    let name = word(Word::Settings, cx);
    round_button("settings", icon, name.clone(), theme)
        .when(has_update, |button| {
            let dot = update_dot(theme).absolute().top(px(5.0)).right(px(5.0));
            button.aria_label(name).aria_description(UPDATE).child(dot)
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

// Leads from the button to the page that has the new version.
pub fn update_dot(theme: &Theme) -> Stateful<Div> {
    div().id("update-dot").flex_none().size(px(8.0)).rounded_full().bg(theme.link)
}

fn bell_button(unseen: u32, theme: &Theme) -> Stateful<Div> {
    let badge = (unseen > 0).then(|| {
        let count = if unseen > MAX_COUNT { format!("{MAX_COUNT}+") } else { unseen.to_string() };
        div()
            .absolute()
            .top(px(2.0))
            .left(px(18.0))
            .h(px(16.0))
            .min_w(px(16.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(BRAND))
            .text_color(white(1.0))
            .text_size(px(11.0))
            .line_height(px(16.0))
            .child(count)
    });
    round_button("notifications", Icon::Notifications, "Notifications", theme).children(badge)
}

// `width` is for the one with a word.
fn account_button(account: AccountState, width: Option<f32>, theme: &Theme, cx: &App) -> Stateful<Div> {
    let button = div().flex().flex_none().items_center().justify_center().rounded_full();
    let hover = theme.chip;
    if let AccountState::SignedIn(photo) = account {
        return reachable(button.id("account"), theme.text)
            .size(px(ACCOUNT_SIZE))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(render_photo(photo, PHOTO, theme));
    }
    let button = button
        .id("sign-in")
        .w(px(width.unwrap_or(ACCOUNT_SIZE)))
        .h(px(ACCOUNT_SIZE))
        .gap(px(6.0))
        .border_1()
        .border_color(theme.outline)
        .text_size(px(SIGN_IN_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.link);
    // Opens what there is to know about it.
    let button = reachable(button, theme.text).cursor_pointer().hover(move |style| style.bg(hover));
    if matches!(account, AccountState::SigningIn) {
        if width.is_some() {
            return button.child("Signing in...");
        }
        return button.tooltip(tooltip("Signing in...")).child(Icon::Account.view(24.0, theme.text_secondary));
    }
    let label = word(Word::SignIn, cx);
    button
        .child(Icon::Account.view(24.0, theme.link))
        .map(|button| if width.is_some() { button.child(label) } else { button.tooltip(tooltip(label)) })
}
