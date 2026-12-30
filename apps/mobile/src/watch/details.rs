use ferristube_innertube::{Chapter, LikeStatus, RichText, Watch as Found};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, FontWeight, ImageSource, Role, ScrollHandle, SharedString, div, px};

use super::{PanelKind, Watch, WatchEvent};
use crate::account::Deed;
use crate::video_row::avatar;

const SIDE: f32 = 12.0;
const AVATAR: f32 = 36.0;
const BUTTON: f32 = 36.0;
const TEASER: f32 = 80.0;

// What YouTube says about the video, ready to be drawn.
pub struct Details {
    pub title: SharedString,
    // The views and the age.
    line: SharedString,
    pub exact_line: SharedString,
    pub likes: Option<SharedString>,
    pub like_status: LikeStatus,
    pub hashtags: RichText,
    pub description: RichText,
    pub description_scroll: ScrollHandle,
    pub chapters: Vec<Chapter>,
    channel: SharedString,
    subscribers: Option<SharedString>,
    avatar: Option<ImageSource>,
    is_verified: bool,
    is_subscribed: bool,
}

impl Details {
    pub fn new(found: Found) -> Self {
        let line = [found.views.as_deref(), found.date.as_deref()];
        let exact = [found.exact_views.as_deref(), found.exact_date.as_deref()];
        let is_liked = found.like_status == LikeStatus::Liked;
        let likes = if is_liked { found.likes_when_liked.or(found.likes) } else { found.likes };
        let channel = found.channel;
        Self {
            title: found.title.into(),
            line: line.into_iter().flatten().collect::<Vec<_>>().join("  ").into(),
            exact_line: exact.into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
            likes: likes.map(Into::into),
            like_status: found.like_status,
            hashtags: found.hashtags,
            description: found.description,
            description_scroll: ScrollHandle::new(),
            chapters: found.chapters,
            channel: channel.credit.unwrap_or(channel.name).into(),
            subscribers: channel.subscribers.map(Into::into),
            avatar: channel.avatar.map(Into::into),
            is_verified: channel.is_verified,
            is_subscribed: channel.is_subscribed,
        }
    }
}

impl Watch {
    pub(super) fn render_details(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.global::<Theme>();
        let details = self.details.as_ref();
        let known = self.video.as_ref();
        let title = self.title().or(known.map(|video| video.title.clone())).unwrap_or_default();
        let pressed = theme.chip;
        let about = div()
            .id("about")
            .role(Role::Button)
            .aria_label("Description")
            .px(px(SIDE))
            .pt(px(SIDE))
            .pb_2()
            .child(
                div()
                    .text_size(px(18.0))
                    .line_height(px(24.0))
                    .font_weight(FontWeight::BOLD)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(title),
            )
            .children(details.map(|details| {
                div()
                    .mt_1()
                    .flex()
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(theme.text_secondary)
                    .child(div().min_w_0().truncate().child(details.line.clone()))
                    .child(div().pl_2().text_color(theme.text).font_weight(FontWeight::MEDIUM).child("...more"))
            }))
            .when(details.is_some(), |about| {
                about
                    .active(move |about| about.bg(pressed))
                    .on_click(cx.listener(|this, _, _, cx| this.show_panel(PanelKind::Description, cx)))
            });
        let head = div().w_full().pb_4().child(about);
        let Some(details) = details else {
            // The list that the video came from knows this much.
            let line = known.filter(|video| !video.line.is_empty()).map(|video| {
                div()
                    .px(px(SIDE))
                    .flex()
                    .items_center()
                    .gap(px(SIDE))
                    .child(avatar(video.avatar.clone(), AVATAR, theme))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(theme.text_secondary)
                            .child(video.line.clone()),
                    )
            });
            return head.children(line);
        };
        head.child(render_channel(details, theme, cx))
            .child(self.render_actions(details, theme, cx))
            .child(self.render_teaser(theme, cx))
    }

    // The first comment, which leads to the others.
    fn render_teaser(&self, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let comments = self.comments.read(cx);
        let pressed = theme.chip_hover;
        let teaser = div()
            .id("comments")
            .role(Role::Button)
            .aria_label("Comments")
            .mx(px(SIDE))
            .p(px(SIDE))
            .h(px(TEASER))
            .rounded(px(12.0))
            .bg(theme.chip)
            .flex()
            .flex_col()
            .gap_2()
            .active(move |teaser| teaser.bg(pressed))
            .on_click(cx.listener(|this, _, _, cx| this.show_panel(PanelKind::Comments, cx)))
            .child(
                div().text_size(px(14.0)).line_height(px(20.0)).font_weight(FontWeight::MEDIUM).child(comments.title()),
            );
        match (comments.first(), comments.message()) {
            (Some((picture, text)), _) => teaser.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(avatar(picture, 24.0, theme))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.0)).child(text)),
            ),
            (None, Some(message)) => {
                teaser.child(div().truncate().text_size(px(13.0)).text_color(theme.text_secondary).child(message))
            }
            (None, None) => teaser.child(div().h(px(24.0)).w(px(200.0)).rounded(px(4.0)).bg(theme.chip)),
        }
    }
}

fn render_channel(details: &Details, theme: &Theme, cx: &Context<Watch>) -> impl IntoElement + use<> {
    let is_subscribed = details.is_subscribed;
    let (background, text) = if is_subscribed { (theme.chip, theme.text) } else { (theme.inverse, theme.inverse_text) };
    let label = if is_subscribed { "Subscribed" } else { "Subscribe" };
    div()
        .px(px(SIDE))
        .py_2()
        .flex()
        .items_center()
        .gap(px(SIDE))
        .child(avatar(details.avatar.clone(), AVATAR, theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(details.channel.clone()),
                )
                .when(details.is_verified, |name| name.child(Icon::Verified.view(14.0, theme.text_secondary)))
                .children(details.subscribers.clone().map(|count| {
                    div().flex_none().pl_1().text_size(px(12.0)).text_color(theme.text_secondary).child(count)
                })),
        )
        .child(
            div()
                .id("subscribe")
                .role(Role::Button)
                .aria_label(label)
                .flex_none()
                .h(px(BUTTON))
                .px_4()
                .flex()
                .items_center()
                .rounded_full()
                .bg(background)
                .text_color(text)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .active(|button| button.opacity(0.8))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(WatchEvent::Needs(Deed::Subscribe))))
                .child(label),
        )
}
