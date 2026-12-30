use std::mem::take;

use ferristube_innertube::{ChannelAbout, ReportForm};
use gpui::prelude::*;
use gpui::{
    Context, Div, Empty, EventEmitter, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, SharedString, Stateful,
    Task, Window, anchored, deferred, div, point, px,
};

use crate::backend::Backend;
use crate::browser::open_in_browser;
use crate::buttons::{BUTTON_ICON, pill};
use crate::cards::{failure, hides_counts, spinner};
use crate::context_menu::{Action, ContextMenu};
use crate::focus_scope::FocusScope;
use crate::fonts::Headline;
use crate::form::reachable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::{PageEvent, Place};
use crate::popover::{Origin, card, popover};
use crate::share_dialog::Shared;
use crate::streamer::{Streamer, without_handles};
use crate::stretch::Stretch;
use crate::theme::{Theme, black};
use crate::tooltip::tooltip;

const WIDTH: f32 = 520.0;
const MARGIN: f32 = 24.0;

// Shown over the whole window.
pub struct AboutPanel {
    backend: Backend,
    id: String,
    url: String,
    name: SharedString,
    description: Option<SharedString>,
    token: Option<String>,
    details: Option<Details>,
    has_failed: bool,
    load: Option<Task<()>>,
    presence: Presence,
    size: Stretch,
    focus: FocusScope,
}

pub enum AboutEvent {
    Page(PageEvent),
    Close,
}

struct Details {
    biography: Option<SharedString>,
    links: Vec<Link>,
    facts: Vec<(Icon, SharedString)>,
    report: Option<ReportForm>,
}

struct Link {
    title: SharedString,
    label: SharedString,
    url: SharedString,
}

impl EventEmitter<AboutEvent> for AboutPanel {}

impl AboutPanel {
    pub fn new(
        id: &str,
        name: SharedString,
        description: Option<SharedString>,
        token: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            id: id.to_owned(),
            url: format!("https://www.youtube.com/channel/{id}"),
            name,
            description,
            token,
            details: None,
            has_failed: false,
            load: None,
            presence: Presence::hidden(),
            focus: FocusScope::new(cx),
            size: Stretch::default(),
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.token.clone() else { return };
        self.has_failed = false;
        let youtube = self.backend.youtube.clone();
        let about = self.backend.run(async move { youtube.channel_about(&token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let about = about.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                this.size.start(cx);
                match about {
                    Ok(about) => this.set(about),
                    Err(error) => {
                        log::error!("the channel's details didn't load: {error:#}");
                        this.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set(&mut self, about: ChannelAbout) {
        if let Some(description) = about.description {
            self.description = Some(description.into());
        }
        let facts = [
            (Icon::Website, about.address),
            (Icon::Country, about.country),
            (Icon::Info, about.joined),
            (Icon::Account, about.subscribers),
            (Icon::Play, about.videos),
            (Icon::Trending, about.views),
        ];
        self.details = Some(Details {
            biography: about.biography.map(Into::into),
            links: about
                .links
                .into_iter()
                .map(|(title, link)| Link { title: title.into(), label: link.label.into(), url: link.url.into() })
                .collect(),
            report: about.report,
            facts: facts.into_iter().filter_map(|(icon, text)| Some((icon, text?.into()))).collect(),
        });
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    fn share(&mut self, cx: &mut Context<Self>) {
        cx.emit(AboutEvent::Page(PageEvent::Act(Action::Share(Shared::link(self.url.clone())))));
    }

    // Without a form from YouTube, its website has one.
    fn report(&mut self, cx: &mut Context<Self>) {
        let form = self.details.as_ref().and_then(|details| details.report.clone());
        let action = form.map_or_else(|| Action::OpenInBrowser(format!("{}/about", self.url)), Action::Report);
        self.close(cx);
        cx.emit(AboutEvent::Page(PageEvent::Act(action)));
    }

    fn render_text(id: &'static str, text: &SharedString, cx: &Context<Self>) -> Stateful<Div> {
        let copied = text.clone();
        div().id(id).child(without_handles(text, cx)).on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                let menu = ContextMenu::text(event.position, copied.to_string());
                cx.emit(AboutEvent::Page(PageEvent::Menu(menu)));
            }),
        )
    }

    fn render_link(index: usize, link: &Link, theme: &Theme, cx: &Context<Self>) -> Div {
        let (url, menu_url) = (link.url.clone(), link.url.clone());
        div().flex().flex_col().pt_3().child(div().font_weight(FontWeight::MEDIUM).child(link.title.clone())).child(
            div().flex().child(
                div()
                    .id(("link", index))
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .text_color(theme.link)
                    .child(link.label.clone())
                    .on_click(cx.listener(move |_, _, _, cx| match Place::at(&url) {
                        Some(place) => {
                            cx.emit(AboutEvent::Close);
                            cx.emit(AboutEvent::Page(PageEvent::Go(place)));
                        }
                        None => open_in_browser(&url, cx),
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                            let menu = ContextMenu::link(event.position, menu_url.to_string());
                            cx.emit(AboutEvent::Page(PageEvent::Menu(menu)));
                        }),
                    ),
            ),
        )
    }

    fn render_details(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let content = div().flex().flex_col();
        let Some(details) = &self.details else {
            return if self.has_failed {
                content.pt_4().child(failure("The rest didn't load.", theme, cx, Self::load))
            } else if self.load.is_some() {
                content.pt_4().items_center().child(spinner(theme))
            } else {
                content
            };
        };
        let is_own = cx.global::<Streamer>().me().has_channel(&self.id);
        let has_no_counts = hides_counts(cx);
        let is_shown = |icon: Icon| !has_no_counts || !matches!(icon, Icon::Account | Icon::Trending);
        let facts = details.facts.iter().filter(|(icon, _)| is_shown(*icon));
        content
            .children(details.biography.as_ref().map(|biography| {
                div().child(heading("Biography")).child(Self::render_text("biography", biography, cx))
            }))
            .when(!details.links.is_empty(), |content| {
                let links = details.links.iter().enumerate();
                content
                    .child(heading("Links").pb_0())
                    .children(links.map(|(index, link)| Self::render_link(index, link, theme, cx)))
            })
            .child(heading("More info"))
            .children(facts.map(|(icon, text)| {
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .py_2()
                    .child(icon.view(24.0, theme.text))
                    .child(div().min_w_0().truncate().child(text.clone()))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .pt_3()
                    .child(
                        pill("share", theme)
                            .child(Icon::Share.view(BUTTON_ICON, theme.text))
                            .child("Share channel")
                            .on_click(cx.listener(|this, _, _, cx| this.share(cx))),
                    )
                    .when(!is_own, |buttons| {
                        let hint = "Report channel (opens in browser)";
                        buttons.child(
                            pill("report", theme)
                                .child(Icon::ReportHistory.view(BUTTON_ICON, theme.text))
                                .child("Report channel")
                                .when(details.report.is_none(), |button| button.tooltip(tooltip(hint)))
                                .on_click(cx.listener(|this, _, _, cx| this.report(cx))),
                        )
                    }),
            )
    }
}

impl Render for AboutPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // It's new each time the panel comes back on screen.
        let is_new = window.use_keyed_state("is-new", cx, |_, _| true);
        if is_new.update(cx, |is_new, _| take(is_new)) {
            self.presence = Presence::opening();
        }
        self.focus.follow(self.presence.is_shown().then_some(0), window, cx);
        let Some(look) = self.presence.look(cx) else {
            cx.emit(AboutEvent::Close);
            return Empty.into_any_element();
        };
        let theme = cx.global::<Theme>();
        let viewport = window.viewport_size();
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let title = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .p(px(MARGIN))
            .pb_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(20.0))
                    .line_height(px(28.0))
                    .headline()
                    .child(self.name.clone()),
            )
            .child(
                reachable(div().id("close"), theme.text)
                    .size(px(40.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .child(Icon::Close.view(24.0, theme.text))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        let content = div()
            .id("about-content")
            .min_h_0()
            .overflow_y_scroll()
            .px(px(MARGIN))
            .pb(px(MARGIN))
            .children(self.description.as_ref().map(|description| {
                div().child(heading("Description").pt_0()).child(Self::render_text("description", description, cx))
            }))
            .child(self.render_details(theme, cx));
        let panel = div()
            .id("about")
            .track_focus(&self.focus.focus)
            .tab_group()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !this.focus.on_key(event, window, cx) && event.keystroke.key == "escape" {
                    this.close(cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .w(px(WIDTH).min(viewport.width - px(2.0 * MARGIN)))
            .max_h(viewport.height - px(2.0 * MARGIN))
            .text_color(theme.text)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(title)
            .child(content);
        let panel = div()
            .occlude()
            .text_area("about")
            .selectable(true)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.size.view(panel));
        let shade = div()
            .id("about-shade")
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(black(0.6 * look.value))
            .when(!look.is_leaving, |shade| {
                shade.occlude().on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close(cx)))
            })
            .child(popover(look, Origin::CENTER, card(theme), panel));
        deferred(anchored().position(point(px(0.0), px(0.0))).child(shade)).into_any_element()
    }
}

fn heading(text: &'static str) -> Div {
    div().pt_5().pb_2().text_size(px(20.0)).line_height(px(28.0)).headline().child(text)
}
