use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_phone_sys::announce;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, ElementId, Entity, EventEmitter, FontWeight, Pixels, Role, ScrollHandle, SharedString,
    Stateful, Subscription, Task, WeakEntity, Window, canvas, div, px, relative,
};

use super::words::{CardWords, Deed, card_words};
use super::{Face, Step, Updates};
use crate::letters::Grows;
use crate::press::Touchable;
use crate::readers::said;
use crate::shell::Shell;
use crate::tabs::bar_height;
use crate::top_bar::icon_button;
use crate::wide::rail;

const WIDEST: f32 = 480.0;
const SPACE: f32 = 12.0;
const BUTTON: f32 = 40.0;
// Between two looks at whether it's a good moment, and so how long everything has to be calm before.
const CALM: Duration = Duration::from_secs(1);

// Tells about a new version above the tabs, and waits for a moment when it interrupts nothing.
pub struct UpdateCard {
    updates: Entity<Updates>,
    shell: WeakEntity<Shell>,
    presence: Presence,
    // The last ones, also while it fades out.
    words: Option<CardWords>,
    shown: Option<Face>,
    // The person has seen enough of this.
    closed: Option<Face>,
    scroll: ScrollHandle,
    height: Rc<Cell<Pixels>>,
    // How much lies between it and the tabs.
    above: Pixels,
    wait: Option<Task<()>>,
    calm: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

// How much it covers above the tabs now.
pub struct CardResized(pub Pixels);

impl EventEmitter<CardResized> for UpdateCard {}

impl UpdateCard {
    pub fn new(shell: WeakEntity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let updates = Updates::of(cx);
        updates.update(cx, |updates, cx| {
            updates.look_back(cx);
            updates.open_once_drawn(window, cx);
        });
        let subscriptions = [
            cx.observe_in(&updates, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_window_visibility(window, |this, _, window, cx| this.follow(window, cx)),
        ];
        Self {
            updates,
            shell,
            presence: Presence::hidden(),
            words: None,
            shown: None,
            closed: None,
            scroll: ScrollHandle::new(),
            height: Rc::default(),
            above: px(0.0),
            wait: None,
            calm: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_shown(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn stay_above(&mut self, height: Pixels, cx: &mut Context<Self>) {
        if self.above != height {
            self.above = height;
            cx.notify();
        }
    }

    pub fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates = self.updates.read(cx);
        let (step, face) = (updates.step, updates.face(cx));
        if step != Step::Due {
            self.calm = None;
        } else if self.calm.is_none() {
            self.install_if_calm(window, cx);
        }
        if self.closed != face {
            self.closed = None;
        }
        match face.filter(|_| self.closed.is_none()) {
            Some(face) if self.is_shown() => self.show(face, cx),
            Some(_) => self.wait(window, cx),
            None => self.hide(cx),
        }
    }

    fn show(&mut self, face: Face, cx: &mut Context<Self>) {
        let words = card_words(face, self.updates.read(cx), cx);
        if self.shown != Some(face) || !self.is_shown() {
            self.shown = Some(face);
            self.scroll = ScrollHandle::new();
            announce(
                &words.line.as_ref().map_or_else(|| words.title.to_string(), |line| format!("{}. {line}", words.title)),
            );
        }
        self.words = Some(words);
        if !self.is_shown() {
            self.presence.set(true);
        }
        if face == Face::News {
            self.updates.read(cx).card_shown();
        }
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.wait = None;
        if self.is_shown() {
            self.presence.set(false);
            self.height.set(px(0.0));
            cx.emit(CardResized(px(0.0)));
            cx.notify();
        }
    }

    // At once, for a video. It comes back after it.
    pub fn make_way(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hide(cx);
        self.presence = Presence::hidden();
        self.wait(window, cx);
    }

    // Nobody tells when the last sheet is gone or the last letter is typed, so this looks now and then. An app that nobody
    // sees doesn't look at all.
    fn wait(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.wait.is_some() || !window.visibility().is_visible() {
            return;
        }
        self.wait = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CALM).await;
                if !matches!(this.update_in(cx, |this, window, cx| this.look(window, cx)), Ok(true)) {
                    break;
                }
            }
        }));
    }

    // Whether to look again later.
    fn look(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(shell) = self.shell.upgrade() else { return false };
        let face = self.updates.read(cx).face(cx).filter(|_| window.visibility().is_visible());
        let Some(face) = face else {
            self.wait = None;
            return false;
        };
        let shell = shell.read(cx);
        if shell.hides_updates(cx) || shell.is_busy(window, cx) {
            return true;
        }
        self.wait = None;
        self.show(face, cx);
        false
    }

    // The downloads are done. Until then, the person may have started something else, or left.
    fn install_if_calm(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.calm = Some(cx.spawn_in(window, async move |this, cx| {
            let _ =
                this.update_in(cx, |this, window, cx| {
                    let Some(shell) = this.shell.upgrade() else { return };
                    let shell = shell.read(cx);
                    let is_calm =
                        window.visibility().is_visible() && !shell.is_watching(cx) && !shell.is_busy(window, cx);
                    this.updates.update(cx, |updates, cx| {
                        if is_calm { updates.install(cx) } else { updates.set_step(Step::Idle, cx) }
                    });
                });
        }));
    }

    fn press(&mut self, deed: Deed, cx: &mut Context<Self>) {
        // It still shows while it goes away.
        if !self.is_shown() {
            return;
        }
        if matches!(deed, Deed::Later | Deed::NoReport) {
            self.close(cx);
        } else {
            self.updates.update(cx, |updates, cx| updates.act(deed, cx));
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let face = self.updates.read(cx).face(cx);
        self.closed = face;
        match face {
            Some(Face::News) => self.updates.update(cx, |updates, cx| updates.act(Deed::Later, cx)),
            Some(Face::Crashed | Face::Reported | Face::NotReported) => {
                self.updates.update(cx, |updates, cx| updates.act(Deed::NoReport, cx));
            }
            _ => {}
        }
        self.hide(cx);
    }

    fn render_button(
        &self,
        index: usize,
        deed: Deed,
        label: SharedString,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let button = button(("update-button", index), label, theme);
        let button = match deed {
            Deed::Update | Deed::Install => {
                button.bg(theme.inverse).text_color(theme.inverse_text).lights_up_in(theme.inverse_text)
            }
            Deed::Later | Deed::NoReport => button,
            _ => button.bg(theme.chip),
        };
        button.on_click(cx.listener(move |this, _, _, cx| this.press(deed, cx)))
    }
}

pub fn button(id: impl Into<ElementId>, label: SharedString, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tall(BUTTON)
        .max_w_full()
        .px_4()
        .flex()
        .items_center()
        .rounded_full()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
        .child(label)
}

impl Render for UpdateCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let (Some(look), Some(words)) = (self.presence.look(cx), &self.words) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>();
        let close = words.can_close.then(|| {
            icon_button("close-update", Icon::Close, word(Word::Close, cx), 24.0, theme)
                .mt(px(-SPACE))
                .mr(px(-SPACE))
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
        });
        let texts = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(words.title.clone()),
            )
            .children(
                words.line.clone().map(|line| said(Role::Paragraph, line).pt_1().text_color(theme.text_secondary)),
            );
        let progress = words.percent.map(|percent| {
            div()
                .id("update-progress")
                .role(Role::ProgressIndicator)
                .aria_label(words.title.clone())
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(100.0)
                .aria_numeric_value(f64::from(percent))
                .mt_3()
                .h(px(4.0))
                .rounded_full()
                .bg(theme.chip_hover)
                .child(div().h_full().w(relative(f32::from(percent) / 100.0)).rounded_full().bg(theme.link))
        });
        let buttons = words.buttons.iter().enumerate();
        let buttons = buttons.map(|(index, (deed, label))| self.render_button(index, *deed, label.clone(), theme, cx));
        let (safe, rail) = (window.insets().safe_area, rail(window));
        let space = window.viewport_size().width - rail - safe.left - safe.right;
        let side = ((space - px(WIDEST)) / 2.0).max(px(SPACE));
        let bottom = bar_height(window) + px(SPACE) + self.above;
        let (known, teller) = (self.height.clone(), cx.weak_entity());
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let height = bounds.size.height + px(SPACE);
            if !look.is_leaving && known.replace(height) != height {
                let teller = teller.clone();
                cx.defer(move |cx| {
                    let _ = teller.update(cx, |_, cx| cx.emit(CardResized(height)));
                });
            }
        };
        page.child(
            div()
                .id("update-card")
                .role(Role::Group)
                .aria_label(words.title.clone())
                .absolute()
                .left(rail + safe.left + side)
                .right(safe.right + side)
                .bottom(bottom)
                .max_h(window.viewport_size().height - safe.top - bottom - px(SPACE))
                .flex()
                .flex_col()
                .when(!look.is_leaving, InteractiveElement::occlude)
                .rounded(px(12.0))
                .border_1()
                .border_color(theme.outline)
                .bg(theme.menu)
                .text_color(theme.text)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .opacity(look.value)
                .child(canvas(measure, |_, (), _, _| {}).absolute().size_full())
                .child(
                    div()
                        .id("update-text")
                        .min_h_0()
                        .p_4()
                        .overflow_y_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.scroll)
                        .child(div().flex().items_start().gap_2().child(texts).children(close))
                        .children(progress)
                        .when(!words.buttons.is_empty(), |text| {
                            text.child(div().pt_3().flex().flex_wrap().gap_2().children(buttons))
                        }),
                ),
        )
    }
}
