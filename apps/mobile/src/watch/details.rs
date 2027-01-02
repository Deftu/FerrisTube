use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::{Clicks, Word, word};
use ferristube_innertube::{ChannelBell, Chapter, LikeStatus, RichText, Watch as Found};
use ferristube_tidy::Part;
use ferristube_ui::Replays;
use ferristube_ui::like_motion::LikeMotion;
use ferristube_ui::plain_text;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, ImageSource, Role, ScrollHandle, SharedString, Stateful, div, px};

use super::{PanelKind, Watch};
use crate::fading_line::fading_line;
use crate::letters::{Grows, are_large, are_usual};
use crate::press::Touchable;
use crate::subscribe_button::{Shape, subscribe_shape, subscribe_word};
use crate::tools::{Tools, hides};
use crate::video_row::avatar;

// Measured from the lower edge of the video: the middles of the title, of the line below it and of the row with the
// channel, and where the card with the comments begins.
const TITLE: f32 = 31.0;
const LINE: f32 = 58.0;
const ROW: f32 = 99.0;
const CARD: f32 = 130.0;
const SIDE: f32 = 12.0;
const TITLE_LINE: f32 = 24.0;
const LINE_LINE: f32 = 16.0;
const BETWEEN_FACTS: f32 = 6.0;
const AVATAR: f32 = 32.0;
const BESIDE_AVATAR: f32 = 8.0;
// With other letters, between the line and that row.
const BELOW_LINE: f32 = 6.0;
// How tall the row is, so that a finger hits its icons.
const TOUCH: f32 = 48.0;
const TEASER: f32 = 83.0;
const TEASER_AVATAR: f32 = 24.0;
const TEASER_LINES: f32 = 16.0;
const RADIUS: f32 = 12.0;
// Until the next video.
const BELOW: f32 = 16.0;

// What YouTube says about the video, ready to be drawn.
pub struct Details {
    pub is_public: bool,
    pub title: SharedString,
    handle: SharedString,
    // The views and the age.
    pub facts: [Option<SharedString>; 2],
    pub like_words: Option<SharedString>,
    like_words_with_yours: Option<SharedString>,
    pub exact_line: SharedString,
    // Written like 2026-03-05.
    pub published: Option<Arc<str>>,
    likes: Option<SharedString>,
    likes_with_yours: Option<SharedString>,
    pub like_status: LikeStatus,
    pub like_motion: LikeMotion,
    pub ratings: Clicks<LikeStatus>,
    pub hashtags: RichText,
    pub description: RichText,
    pub description_scroll: ScrollHandle,
    pub chapters: Vec<Chapter>,
    pub replays: Option<Rc<Replays>>,
    channel: SharedString,
    avatar: Option<ImageSource>,
    pub bell: ChannelBell,
    // More than one for a video that several made together.
    pub creators: Vec<Creator>,
}

pub struct Creator {
    pub id: String,
    pub name: SharedString,
    pub avatar: Option<ImageSource>,
    pub is_subscribed: bool,
    // A change is on its way.
    pub is_busy: bool,
}

fn plain_spaces(text: &str) -> String {
    text.replace('\u{a0}', " ")
}

impl Details {
    pub fn new(found: Found) -> Self {
        let likes = |count: &Option<String>| {
            count.as_deref().map(|count| format!("{count} {}", if count == "1" { "like" } else { "likes" }).into())
        };
        // In another language, YouTube's own text has the same number as its button, only with other spaces.
        let words = found.likes_in_words.as_deref().map(plain_spaces);
        let words = words.filter(|words| !words.ends_with(" like") && !words.ends_with(" likes"));
        let words = words.zip(found.likes.as_deref().map(plain_spaces)).filter(|(words, count)| words.contains(count));
        let own = |count: &Option<String>| {
            let (words, number) = words.as_ref()?;
            Some(SharedString::from(words.replacen(number, count.as_deref()?, 1)))
        };
        let like_words = own(&found.likes).or_else(|| likes(&found.likes));
        let like_words_with_yours = own(&found.likes_when_liked).or_else(|| likes(&found.likes_when_liked));
        let exact = [found.exact_views.as_deref(), found.exact_date.as_deref()];
        let mut channel = found.channel;
        let several = take(&mut channel.collaborators).into_iter().filter(|creator| !creator.id.is_empty());
        let mut creators: Vec<_> = several
            .map(|creator| Creator {
                is_subscribed: creator.is_subscribed.unwrap_or(false),
                id: creator.id,
                name: creator.name.into(),
                avatar: creator.avatar.map(Into::into),
                is_busy: false,
            })
            .collect();
        if creators.is_empty() && !channel.id.is_empty() {
            creators.push(Creator {
                id: channel.id,
                name: channel.name.clone().into(),
                avatar: channel.avatar.clone().map(Into::into),
                is_subscribed: channel.is_subscribed,
                is_busy: false,
            });
        }
        Self {
            is_public: found.is_public,
            title: found.title.into(),
            handle: channel.handle.take().unwrap_or_else(|| channel.name.clone()).into(),
            facts: [found.views, found.date].map(|fact| fact.map(Into::into)),
            like_words,
            like_words_with_yours,
            published: found.published.map(|day| day.to_string().into()),
            exact_line: exact.into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
            likes: found.likes.map(Into::into),
            likes_with_yours: found.likes_when_liked.map(Into::into),
            like_status: found.like_status,
            like_motion: LikeMotion::new(found.like_animation),
            ratings: Clicks::new(found.like_status),
            hashtags: found.hashtags,
            description: found.description,
            description_scroll: ScrollHandle::new(),
            chapters: found.chapters,
            replays: found.most_replayed.map(|data| Rc::new(Replays::new(data))),
            channel: channel.credit.unwrap_or(channel.name).into(),
            avatar: channel.avatar.map(Into::into),
            bell: channel.bell,
            creators,
        }
    }

    pub fn likes(&self) -> Option<SharedString> {
        let with_yours = self.likes_with_yours.clone().filter(|_| self.like_status == LikeStatus::Liked);
        with_yours.or_else(|| self.likes.clone())
    }

    fn like_words(&self) -> Option<SharedString> {
        let with_yours = self.like_words_with_yours.clone().filter(|_| self.like_status == LikeStatus::Liked);
        with_yours.or_else(|| self.like_words.clone())
    }
}

impl Watch {
    pub(super) fn render_details(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.global::<Theme>();
        let details = self.details.as_ref();
        let known = self.video.as_ref();
        let title = self.title().or(known.map(|video| video.title.clone())).unwrap_or_default();
        let better = known.and_then(|video| cx.global::<Tools>().branding(&video.id, &title, cx));
        let title = better.and_then(|better| better.title.clone()).unwrap_or(title);
        let above_title = TITLE - TITLE_LINE / 2.0;
        let below_title = LINE - TITLE - (TITLE_LINE + LINE_LINE) / 2.0;
        let about = div()
            .id("about")
            .role(Role::Button)
            .aria_label(word(Word::Description, cx))
            .tall(ROW - TOUCH / 2.0)
            .when(!are_usual(), |about| about.pb(px(BELOW_LINE)))
            .px(px(SIDE))
            .pt(px(above_title))
            .flex()
            .flex_col()
            .gap(px(below_title))
            .child(
                fading_line(title, theme, cx)
                    .text_size(px(18.0))
                    .line_height(px(TITLE_LINE))
                    .font_weight(FontWeight::BOLD),
            )
            .child(match details {
                Some(details) => self.render_facts(details, theme, cx).into_any_element(),
                None => waiting_bar(180.0, theme).into_any_element(),
            })
            .when(details.is_some(), |about| {
                about.ripples(theme).on_click(cx.listener(|this, _, _, cx| this.show_panel(PanelKind::Description, cx)))
            });
        // With large letters, the buttons go below the channel if they have to.
        let row = div().tall(TOUCH).pl(px(SIDE)).flex().items_center().when(are_large(), Styled::flex_wrap);
        let head = div().w_full().pb(px(BELOW)).child(about);
        let Some(details) = details else {
            // The list that the video came from knows this much.
            let picture = known.and_then(|video| video.avatar.clone());
            return head
                .child(row.child(avatar(picture, AVATAR, theme)))
                .child(teaser_card(theme).mt(px(CARD - ROW - TOUCH / 2.0)).children(waiting_teaser(theme)));
        };
        let who = div()
            .id("channel")
            .role(Role::Button)
            .aria_label(details.channel.clone())
            .flex_none()
            .rounded_full()
            .lights_up(theme)
            .on_click(cx.listener(|this, _, _, cx| {
                match this.details.as_ref().map_or(&[][..], |details| &details.creators) {
                    [] => {}
                    [one] => {
                        let id = one.id.clone();
                        this.open_channel(&id, cx);
                    }
                    _ => this.offer_channels(cx),
                }
            }))
            .child(avatar(details.avatar.clone(), AVATAR, theme));
        if self.is_saved {
            let row = row.gap(px(BESIDE_AVATAR)).child(who).children(self.render_download(theme, cx));
            return head.child(row.child(Self::render_way_online(theme, cx)));
        }
        let row = row
            .child(who)
            .child(
                div()
                    .map(|place| if are_large() { place.flex_none() } else { place.flex_1().min_w_0() })
                    .pl(px(BESIDE_AVATAR))
                    .flex()
                    .children(self.render_subscribe(theme, cx)),
            )
            .child(self.render_actions(details, theme, cx).when(are_large(), Styled::ml_auto));
        let between = CARD - ROW - TOUCH / 2.0;
        head.child(row)
            .children(self.render_course(theme, cx).map(|course| course.mt(px(between))))
            .children(self.render_notes(theme, cx).map(|note| note.mt(px(between))))
            .children(self.render_chat_card(theme, cx).map(|card| card.mt(px(between))))
            .when(self.has_comment_card(cx), |head| head.child(self.render_teaser(theme, cx).mt(px(between))))
            .child(self.cards.clone())
    }

    // One line, which ends where "more" begins.
    fn render_facts(&self, details: &Details, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let loud =
            |text: SharedString| div().flex_none().text_color(theme.text).font_weight(FontWeight::MEDIUM).child(text);
        let likes = details.like_words().filter(|_| !hides(Part::LikeButtons, cx));
        let facts = likes.into_iter().chain(details.facts.iter().flatten().cloned());
        div()
            .w_full()
            .flex()
            .gap(px(BETWEEN_FACTS))
            .text_size(px(12.0))
            .line_height(px(LINE_LINE))
            .text_color(theme.text_secondary)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .gap_x(px(BETWEEN_FACTS))
                    .when(are_large(), Styled::flex_wrap)
                    .child(loud(details.handle.clone()))
                    .children(facts.map(|fact| div().flex_none().child(fact))),
            )
            .child(loud(word(Word::More, cx)))
    }

    // For a video that several made together, the button leads to all of them.
    fn render_subscribe(&self, theme: &Theme, cx: &Context<Self>) -> Option<AnyElement> {
        if let Some((button, _)) = &self.subscribe_button {
            return Some(button.clone().into_any_element());
        }
        let creators = &self.details.as_ref()?.creators;
        let is_on = !creators.is_empty() && creators.iter().all(|creator| creator.is_subscribed);
        let button = subscribe_shape(is_on, Shape::Small, theme, cx);
        let button = button.on_click(cx.listener(|this, _, _, cx| this.offer_creators(cx)));
        (!creators.is_empty()).then(|| button.child(subscribe_word(is_on, cx)).into_any_element())
    }

    // The first comment, which leads to the others.
    fn render_teaser(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let comments = self.comments.read(cx);
        let title = div()
            .flex()
            .items_center()
            .gap(px(BETWEEN_FACTS))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(div().font_weight(FontWeight::MEDIUM).child(word(Word::Comments, cx)))
            .children(self.comment_count.clone().map(|count| div().text_color(theme.text_secondary).child(count)));
        let card = teaser_card(theme)
            .id("comments")
            .role(Role::Button)
            .aria_label(word(Word::Comments, cx))
            .ripples(theme)
            .on_click(cx.listener(|this, _, _, cx| this.show_panel(PanelKind::Comments, cx)));
        let text = div().flex_1().min_w_0().text_size(px(12.0)).line_height(px(TEASER_LINES));
        match (comments.first(), comments.message()) {
            (Some((picture, words)), _) => card.child(title).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(BESIDE_AVATAR))
                    .child(avatar(picture, TEASER_AVATAR, theme))
                    .child(text.line_clamp(2).text_ellipsis().child(plain_text(words))),
            ),
            (None, Some(message)) => card.child(title).child(text.text_color(theme.text_secondary).child(message)),
            (None, None) => card.children(waiting_teaser(theme)),
        }
    }
}

fn teaser_card(theme: &Theme) -> Div {
    div()
        .mx(px(SIDE))
        .tall(TEASER)
        .when(!are_usual(), |card| card.pb(px(10.0)))
        .px(px(SIDE))
        .pt(px(10.0))
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(theme.chip)
        .flex()
        .flex_col()
        .gap(px(6.0))
}

fn waiting_bar(width: f32, theme: &Theme) -> Div {
    div().h(px(12.0)).w(px(width)).rounded(px(4.0)).bg(theme.chip)
}

fn waiting_teaser(theme: &Theme) -> [Div; 2] {
    [waiting_bar(90.0, theme).my(px(4.0)), waiting_bar(220.0, theme).my(px(8.0))]
}
