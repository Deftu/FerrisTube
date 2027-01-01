use std::sync::Arc;

use ferristube_backend::{Word, word};
use ferristube_context::{Article, Claim, INFO, KEY, KEY_PAGE, KEY_STEPS, Problem, Source, Sources, explorer};
use ferristube_innertube::{ChannelAbout, RichText, Target, Watch};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, ElementId, Empty, Entity, EventEmitter, Focusable, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, Role, SharedString, Stateful, Subscription, Task, Window, div, px,
};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::browser::open_in_browser;
use crate::buttons::{BUTTON, idle_pill, pill};
use crate::context_menu::ContextMenu;
use crate::extensions::Extensions;
use crate::form::{focusable, link};
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::secrets::Secrets;
use crate::streamer::{Streamer, YOU, is_hidden_channel, without_handles};
use crate::stretch::Stretch;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;

const LICENSE: &str = "https://creativecommons.org/licenses/by-sa/4.0/";
// The rest shows on demand.
const FIRST_LINKS: usize = 6;

// The "Context" row below the description. Closed, it asks nobody anything, unless the user wants it for every video.
pub struct ContextPanel {
    backend: Backend,
    video: Option<Video>,
    is_open: bool,
    size: Stretch,
    lists: Vec<List>,
    channel: Part<Option<SharedString>>,
    article: Part<Option<Excerpt>>,
    checks: Checks,
    query: Entity<TextInput>,
    // What `query` was filled with. The user can have written something else since.
    filled: SharedString,
    key: Entity<TextInput>,
    is_adding_key: bool,
    _subscriptions: [Subscription; 5],
}

struct Video {
    title: SharedString,
    channel_id: SharedString,
    channel_name: SharedString,
    channel_url: SharedString,
    subscribers: Option<String>,
    description: RichText,
}

struct List {
    title: &'static str,
    links: Vec<Link>,
    // Reads like "Show all 10". Nothing if they all show.
    more: Option<SharedString>,
}

struct Link {
    name: SharedString,
    host: SharedString,
    url: SharedString,
}

struct Excerpt {
    title: SharedString,
    text: SharedString,
    url: SharedString,
}

enum Part<T> {
    Waiting,
    Loading { _load: Task<()> },
    Failed,
    Ready(T),
}

enum Checks {
    Idle,
    Loading { _load: Task<()> },
    Failed { message: &'static str, is_about_key: bool },
    Ready(Vec<Check>),
}

struct Check {
    text: SharedString,
    claimant: Option<SharedString>,
    reviews: Vec<Verdict>,
}

struct Verdict {
    publisher: SharedString,
    // The rating in the publisher's words, and the date.
    details: SharedString,
    url: SharedString,
}

impl EventEmitter<PageEvent> for ContextPanel {}

impl ContextPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| TextInput::new("Search fact-checks", cx));
        let key = cx.new(|cx| TextInput::hidden("Paste your key", cx));
        let subscriptions = [
            cx.subscribe(&query, |_, _, _: &Edited, cx| cx.notify()),
            cx.subscribe(&key, |_, _, _: &Edited, cx| cx.notify()),
            cx.observe_global::<Secrets>(|this, cx| {
                // Another key can have another answer.
                this.checks = Checks::Idle;
                this.load_early(cx);
                cx.notify();
            }),
            cx.observe_global::<Streamer>(|this, cx| {
                if *this.query.read(cx).text() == this.filled {
                    this.fill_query(cx);
                }
                cx.notify();
            }),
            cx.observe_global::<Extensions>(|this, cx| {
                if cx.global::<Extensions>().context().is_none() {
                    this.reset(cx);
                }
                this.load_early(cx);
                cx.notify();
            }),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            video: None,
            is_open: false,
            size: Stretch::default(),
            lists: Vec::new(),
            channel: Part::Waiting,
            article: Part::Waiting,
            checks: Checks::Idle,
            query,
            filled: SharedString::default(),
            key,
            is_adding_key: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.video = None;
        self.reset(cx);
        cx.notify();
    }

    pub fn set(&mut self, watch: &Watch, cx: &mut Context<Self>) {
        self.clear(cx);
        self.video = Some(Video {
            title: watch.title.clone().into(),
            channel_id: watch.channel.id.clone().into(),
            channel_name: watch.channel.name.clone().into(),
            channel_url: format!("https://www.youtube.com/channel/{}", watch.channel.id).into(),
            subscribers: watch.channel.subscribers.clone(),
            description: watch.description.clone(),
        });
        self.fill_query(cx);
        self.load_early(cx);
    }

    fn fill_query(&mut self, cx: &mut Context<Self>) {
        let Some(video) = &self.video else { return };
        self.filled = without_handles(&video.title, cx);
        self.query.update(cx, |query, cx| query.set_text(self.filled.clone(), cx));
    }

    // Closes the row and stops waiting for answers.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.size.stop();
        self.lists.clear();
        self.channel = Part::Waiting;
        self.article = Part::Waiting;
        self.checks = Checks::Idle;
        self.set_adding_key(false, cx);
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.is_open = !self.is_open;
        if self.is_open {
            self.size.start(cx);
            self.load(cx);
        } else {
            self.size.close_to(px(0.0), cx);
        }
        cx.notify();
    }

    fn load_early(&mut self, cx: &mut Context<Self>) {
        let is_wanted = cx.global::<Extensions>().context().is_some_and(|(_, choices)| choices.loads_always);
        if is_wanted && self.video.is_some() {
            self.load(cx);
            if matches!(self.checks, Checks::Idle) {
                self.search(cx);
            }
        }
    }

    // Loads what isn't there yet. Fact-checks wait for the user, who may want other words than the title.
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.lists.is_empty() {
            self.sort_links(None);
        }
        if matches!(self.channel, Part::Waiting | Part::Failed) {
            self.load_channel(cx);
        }
        if matches!(self.article, Part::Waiting | Part::Failed) {
            self.load_article(cx);
        }
    }

    fn sort_links(&mut self, about: Option<&ChannelAbout>) {
        let Some(video) = &self.video else { return };
        let links = video.description.links.iter().filter_map(|link| match &link.target {
            Target::Web(url) => Some((link.range.clone(), url.as_str())),
            _ => None,
        });
        let own = about.into_iter().flat_map(|about| about.links.iter().map(|(_, link)| link.url.as_str()));
        let sources = Sources::read(&video.description.text, links, own);
        let is_sorted = !sources.references.is_empty() || !sources.creator.is_empty();
        let list = |title, links: Vec<Source>| List {
            title,
            more: (links.len() > FIRST_LINKS).then(|| format!("Show all {}", links.len()).into()),
            links: links.into_iter().map(Link::from).collect(),
        };
        self.lists = [
            list("References", sources.references),
            list("Profiles, shops and support pages", sources.creator),
            list(if is_sorted { "Other links" } else { "Links" }, sources.other),
        ]
        .into_iter()
        .filter(|list| !list.links.is_empty())
        .collect();
    }

    fn load_channel(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.video.as_ref().map(|video| video.channel_id.clone()) else { return };
        let youtube = self.backend.youtube.clone();
        let about = self.backend.run(async move {
            let page = youtube.channel(&id, None).await?;
            match page.about {
                Some(token) => youtube.channel_about(&token).await,
                None => Ok(ChannelAbout::default()),
            }
        });
        let load = cx.spawn(async move |this, cx| {
            let about = about.await;
            let _ = this.update(cx, |this, cx| {
                this.size.start(cx);
                this.channel = match about {
                    Ok(about) => {
                        this.sort_links(Some(&about));
                        let subscribers = this.video.as_ref().and_then(|video| video.subscribers.clone());
                        let facts = [about.joined, about.country, about.subscribers.or(subscribers)];
                        let facts: Vec<_> = facts.into_iter().flatten().collect();
                        Part::Ready((!facts.is_empty()).then(|| facts.join(" • ").into()))
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "the channel's details didn't load: {error:#}");
                        Part::Failed
                    }
                };
                cx.notify();
            });
        });
        self.channel = Part::Loading { _load: load };
    }

    fn load_article(&mut self, cx: &mut Context<Self>) {
        let Some((context, _)) = cx.global::<Extensions>().context() else { return };
        let Some(id) = self.video.as_ref().map(|video| video.channel_id.clone()) else { return };
        let article = self.backend.run(async move { context.article(&id).await });
        let load = cx.spawn(async move |this, cx| {
            let article = article.await;
            let _ = this.update(cx, |this, cx| {
                this.size.start(cx);
                this.article = match article {
                    Ok(article) => Part::Ready(article.map(Into::into)),
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Warn),
                            "the article about the channel didn't load: {error:#}"
                        );
                        Part::Failed
                    }
                };
                cx.notify();
            });
        });
        self.article = Part::Loading { _load: load };
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(key) = cx.global::<Secrets>().get(INFO.id, KEY) else { return };
        let Some((context, _)) = cx.global::<Extensions>().context() else { return };
        let query = self.query.read(cx).text().clone();
        if query.trim().is_empty() {
            return;
        }
        let claims = self.backend.run(async move { Ok(context.fact_checks(&query, &key).await) });
        let load = cx.spawn(async move |this, cx| {
            let claims = claims.await.unwrap_or_else(|error| Err(Problem::Other(Arc::new(error))));
            let _ = this.update(cx, |this, cx| {
                this.size.start(cx);
                this.checks = match claims {
                    Ok(claims) => Checks::Ready(claims.into_iter().map(Into::into).collect()),
                    Err(problem) => {
                        log::warn!("the search for fact-checks failed: {problem}");
                        explain(&problem)
                    }
                };
                cx.notify();
            });
        });
        self.size.start(cx);
        self.checks = Checks::Loading { _load: load };
        cx.notify();
    }

    fn set_adding_key(&mut self, is_adding: bool, cx: &mut Context<Self>) {
        self.is_adding_key = is_adding;
        self.key.update(cx, |key, cx| key.set_text("", cx));
    }

    fn show_key_form(&mut self, is_shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.size.start(cx);
        self.set_adding_key(is_shown, cx);
        if is_shown {
            window.focus(&self.key.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.key.read(cx).text().trim().to_owned();
        if !key.is_empty() {
            Secrets::save(INFO.id, KEY, key, cx);
            self.show_key_form(false, window, cx);
        }
    }

    fn remove_key(&mut self, cx: &mut Context<Self>) {
        self.size.start(cx);
        Secrets::remove(INFO.id, KEY, cx);
    }

    fn render_body(&self, video: &Video, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        div()
            .pt_2()
            .pb_1()
            .flex()
            .flex_col()
            .gap_6()
            .child(self.render_sources(theme, cx))
            .child(self.render_channel(video, theme, cx))
            .child(self.render_checks(theme, window, cx))
    }

    fn render_sources(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let lists = self.lists.iter().enumerate().map(|(index, list)| {
            let shown = if list.more.is_some() { FIRST_LINKS } else { list.links.len() };
            let links = list.links.iter().take(shown).enumerate();
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(FontWeight::MEDIUM).child(list.title))
                .children(links.map(|(at, link)| {
                    let id = ElementId::NamedInteger(link.url.clone(), at as u64);
                    let view = outside(id, without_handles(&link.name, cx), &link.url, theme, cx);
                    let has_host = link.host != link.name;
                    div().flex().items_center().gap_2().child(view).when(has_host, |row| {
                        row.child(div().flex_none().text_color(theme.text_secondary).child(link.host.clone()))
                    })
                }))
                .when_some(list.more.clone(), |view, more| {
                    let more = quiet(("more-links", index), more, theme);
                    view.child(div().flex().child(more.on_click(cx.listener(move |this, _, _, cx| {
                        this.size.start(cx);
                        if let Some(list) = this.lists.get_mut(index) {
                            list.more = None;
                        }
                        cx.notify();
                    }))))
                })
        });
        let is_empty = self.lists.is_empty();
        section("Links from the video")
            .child(note("From the video's description.", theme))
            .children(lists)
            .when(is_empty, |view| view.child("The description has no links to other websites."))
    }

    fn render_channel(&self, video: &Video, theme: &Theme, cx: &Context<Self>) -> Div {
        if is_hidden_channel(Some(&video.channel_id), cx) {
            return section("Channel").child(div().font_weight(FontWeight::MEDIUM).child(YOU));
        }
        let source = |text: &'static str, name: SharedString, url: &SharedString, id: &'static str| {
            note(text, theme).flex().flex_wrap().items_center().gap_1().child(outside(id.into(), name, url, theme, cx))
        };
        let facts = match &self.channel {
            Part::Waiting | Part::Loading { .. } => note("Loading...", theme),
            Part::Failed => self.render_retry("retry-channel", "YouTube's details didn't load.", theme, cx),
            Part::Ready(facts) => div()
                .child(facts.clone().unwrap_or_else(|| "YouTube shows no details about this channel.".into()))
                .child(source("From", "YouTube".into(), &video.channel_url, "channel-source")),
        };
        let article = match &self.article {
            Part::Waiting | Part::Loading { .. } => note("Looking for a Wikipedia article...", theme),
            Part::Failed => self.render_retry("retry-article", "Wikipedia's article didn't load.", theme, cx),
            Part::Ready(None) => div().child("No Wikipedia article clearly belongs to this channel."),
            Part::Ready(Some(article)) => div().child(article.text.clone()).child(
                source("From Wikipedia:", article.title.clone(), &article.url, "article-source")
                    .child("under")
                    .child(outside("article-license".into(), "CC BY-SA 4.0", &LICENSE.into(), theme, cx)),
            ),
        };
        section("Channel")
            .child(div().font_weight(FontWeight::MEDIUM).child(video.channel_name.clone()))
            .child(facts)
            .child(article)
    }

    fn render_retry(&self, id: &'static str, text: &'static str, theme: &Theme, cx: &Context<Self>) -> Div {
        let retry = quiet(id, "Try again", theme).on_click(cx.listener(|this, _, _, cx| {
            this.load(cx);
            cx.notify();
        }));
        div().flex().flex_wrap().items_center().gap_2().child(text).child(retry)
    }

    fn render_checks(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let has_key = cx.global::<Secrets>().is_set(INFO.id, KEY);
        let has_query = !self.query.read(cx).text().trim().is_empty();
        let search = button("search-checks", word(Word::Search, cx), has_query, theme)
            .when(has_query, |button| button.on_click(cx.listener(|this, _, _, cx| this.search(cx))));
        let browse = button("browse-checks", "Show in browser", has_query, theme).when(has_query, |button| {
            button.on_click(cx.listener(|this, _, _, cx| open_in_browser(&explorer(this.query.read(cx).text()), cx)))
        });
        let form = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let is_typing = this.query.focus_handle(cx).is_focused(window);
                if is_typing && event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.search(cx);
                }
            }))
            .child(field(&self.query, theme, window, cx))
            .when(has_key, |form| form.child(search))
            .child(browse);
        section("Published fact-checks")
            .child(note("Fact-checks about this topic, not about this video. You can change the search text.", theme))
            .child(form)
            .children(self.render_results(theme, cx))
            .child(self.render_key(has_key, theme, window, cx))
    }

    fn render_results(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let google = || {
            let url = "https://toolbox.google.com/factcheck/explorer".into();
            let google = outside("checks-source".into(), "Google Fact Check Tools", &url, theme, cx);
            note("From", theme).flex().flex_wrap().items_center().gap_1().child(google)
        };
        Some(match &self.checks {
            Checks::Idle => return None,
            Checks::Loading { .. } => note("Searching...", theme),
            Checks::Failed { message, is_about_key } => div().child(*message).when(*is_about_key, |view| {
                view.child(div().mx(px(-2.0)).flex().child(link(
                    "open-google-cloud",
                    "Open Google Cloud",
                    KEY_PAGE,
                    theme,
                )))
            }),
            Checks::Ready(checks) if checks.is_empty() => div()
                .child("No published fact-checks found for this text. That doesn't mean the video is right.")
                .child(google()),
            Checks::Ready(checks) => div()
                .flex()
                .flex_col()
                .gap_4()
                .children(checks.iter().enumerate().map(|(index, check)| check.view(index, theme, cx)))
                .child(google()),
        })
    }

    fn render_key(&self, has_key: bool, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let problem = cx.global::<Secrets>().problem(INFO.id, KEY);
        let form = self.is_adding_key.then(|| self.render_key_form(theme, window, cx));
        let opens = |id, text: &'static str| {
            quiet(id, text, theme).on_click(cx.listener(|this, _, window, cx| this.show_key_form(true, window, cx)))
        };
        let row = div().flex().flex_wrap().items_center().gap_3().text_color(theme.text_secondary);
        let row = if has_key {
            let remove =
                quiet("remove-key", "Remove", theme).on_click(cx.listener(|this, _, _, cx| this.remove_key(cx)));
            row.child("Key saved").child(opens("change-key", "Change")).child(remove)
        } else {
            row.child(opens("add-key", "Add a Google key to see results here"))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(form.is_none().then_some(row))
            .children(form)
            .children(problem.map(|problem| div().child(problem)))
    }

    fn render_key_form(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let has_text = !self.key.read(cx).text().trim().is_empty();
        let save = button("save-key", "Save", has_text, theme)
            .when(has_text, |button| button.on_click(cx.listener(|this, _, window, cx| this.save_key(window, cx))));
        let cancel = button("cancel-key", word(Word::Cancel, cx), true, theme)
            .on_click(cx.listener(|this, _, window, cx| this.show_key_form(false, window, cx)));
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() || !this.key.focus_handle(cx).is_focused(window) {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "enter" => this.save_key(window, cx),
                    "escape" => this.show_key_form(false, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(field(&self.key, theme, window, cx))
            .child(save)
            .child(cancel);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(KEY_STEPS)
            .child(div().mx(px(-2.0)).flex().child(link("open-key-page", "Open Google Cloud", KEY_PAGE, theme)))
            .child(row)
            .child(note("The key stays on this computer, in the system's password store. Only Google gets it.", theme))
    }
}

impl Render for ContextPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_on = cx.global::<Extensions>().context().is_some();
        let Some(video) = self.video.as_ref().filter(|_| is_on) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let hover = theme.chip;
        let is_open = self.is_open;
        let arrow = if is_open { Icon::ExpandLess } else { Icon::ExpandMore };
        let row = focusable("context", theme)
            .role(Role::Button)
            .aria_expanded(is_open)
            .px(px(10.0))
            .h(px(44.0))
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(12.0))
            .when(!is_open, |row| row.hover(move |style| style.bg(hover)))
            .child(Icon::Context.view(24.0, theme.text))
            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child("Context"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text_secondary)
                    .child("Links, channel and published fact-checks"),
            )
            .child(arrow.view(24.0, theme.text))
            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)));
        let body: Option<AnyElement> = (is_open || self.size.is_closing()).then(|| {
            let body = div().px_3().pb_3().child(self.render_body(video, window, cx));
            self.size.view(body).into_any_element()
        });
        div()
            .w_full()
            .rounded(px(12.0))
            .bg(theme.chip)
            .text_color(theme.text)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(row)
            .children(body)
            .into_any_element()
    }
}

impl Check {
    fn view(&self, index: usize, theme: &Theme, cx: &Context<ContextPanel>) -> Div {
        let reviews = self.reviews.iter().enumerate().map(|(at, review)| {
            let id = ElementId::NamedInteger(review.url.clone(), (index * 10 + at) as u64);
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_2()
                .child(outside(id, review.publisher.clone(), &review.url, theme, cx))
                .child(div().min_w_0().child(review.details.clone()))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::MEDIUM).child(self.text.clone()))
            .children(self.claimant.clone().map(|claimant| div().text_color(theme.text_secondary).child(claimant)))
            .children(reviews)
    }
}

impl From<Claim> for Check {
    fn from(claim: Claim) -> Self {
        let reviews = claim.reviews.into_iter().map(|review| {
            let rating = review.rating.map(|rating| format!("“{rating}”"));
            let details: Vec<_> = [rating, review.date].into_iter().flatten().collect();
            Verdict {
                publisher: review.publisher.into(), details: details.join(" • ").into(), url: review.url.into()
            }
        });
        Self {
            text: format!("“{}”", claim.text).into(),
            claimant: claim.claimant.map(|claimant| format!("Claimed by: {claimant}").into()),
            reviews: reviews.collect(),
        }
    }
}

impl From<Article> for Excerpt {
    fn from(article: Article) -> Self {
        Self { title: article.title.into(), text: article.text.into(), url: article.url.into() }
    }
}

impl From<Source> for Link {
    fn from(source: Source) -> Self {
        Self { name: source.name.into(), host: source.host.into(), url: source.url.into() }
    }
}

fn explain(problem: &Problem) -> Checks {
    let (message, is_about_key) = match problem {
        Problem::WrongKey => {
            ("Google doesn't accept your key. Check that you pasted all of it, or create a new one.", true)
        }
        Problem::RestrictedKey => (
            "Your key isn't allowed to do this search. Open it under Credentials in Google Cloud and allow the Fact Check Tools API.",
            true,
        ),
        Problem::ApiIsOff => (
            "The Fact Check Tools API isn't enabled in your Google Cloud project. Enable it, wait a few minutes and search again.",
            true,
        ),
        Problem::QuotaIsUsed => (
            "Your key has reached Google's limit for now. Try again later, or show the results in your browser.",
            false,
        ),
        Problem::Other(_) => {
            ("The search didn't work. Try again in a moment, or show the results in your browser.", false)
        }
    };
    Checks::Failed { message, is_about_key }
}

fn section(title: &'static str) -> Div {
    let title = div().text_size(px(16.0)).line_height(px(22.0)).font_weight(FontWeight::MEDIUM).child(title);
    div().flex().flex_col().gap_2().child(title)
}

fn note(text: &'static str, theme: &Theme) -> Div {
    div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text)
}

fn quiet(id: impl Into<ElementId>, text: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    focusable(id, theme)
        .role(Role::Button)
        // Lines its text up with the text around it, and leaves room for the focus ring.
        .mx(px(-2.0))
        .rounded(px(4.0))
        .text_color(theme.link)
        .hover(|style| style.underline())
        .child(text.into())
}

fn outside(
    id: ElementId,
    text: impl Into<SharedString>,
    url: &SharedString,
    theme: &Theme,
    cx: &Context<ContextPanel>,
) -> Stateful<Div> {
    let (opened, copied) = (url.clone(), url.clone());
    focusable(id, theme)
        .flex_shrink_1()
        .min_w_0()
        .role(Role::Link)
        .mx(px(-2.0))
        .rounded(px(4.0))
        .truncate()
        .text_color(theme.link)
        .hover(|style| style.underline())
        .child(text.into())
        .on_click(cx.listener(move |_, _, _, cx| match Place::at(&opened) {
            Some(place) => cx.emit(PageEvent::Go(place)),
            None => open_in_browser(&opened, cx),
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Menu(ContextMenu::link(event.position, copied.to_string())));
            }),
        )
}

fn button(id: &'static str, label: impl Into<SharedString>, is_active: bool, theme: &Theme) -> Stateful<Div> {
    if is_active { pill(id, theme) } else { idle_pill(id, theme) }.role(Role::Button).child(label.into())
}

fn field(input: &Entity<TextInput>, theme: &Theme, window: &Window, cx: &App) -> Div {
    let focus = input.focus_handle(cx);
    let border = if focus.is_focused(window) { theme.link } else { theme.outline };
    div()
        .flex_1()
        .min_w(px(240.0))
        .h(px(BUTTON))
        .px_4()
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(theme.page())
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.focus(&focus, cx);
            window.prevent_default();
        })
        .child(input.clone())
}
