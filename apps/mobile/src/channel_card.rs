use ferristube_innertube::FoundChannel;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, ImageSource, Role, SharedString, Stateful, Subscription, div, px,
};

use crate::destination::PageEvent;
use crate::letters::{Grows, are_large};
use crate::press::Touchable;
use crate::subscribe_button::{Shape, SubscribeButton};
use crate::video_row::avatar;

// Guessed.
// With large letters, the button goes below the words if there's less than this for them.
const LEAST_WORDS: f32 = 200.0;
const PICTURE: f32 = 72.0;
const ROW: f32 = 104.0;
const SIDE: f32 = 12.0;
// The website's own mark between the parts.
const SENT_DOT: &str = " • ";

// A channel that a search found.
pub struct ChannelCard {
    pub id: SharedString,
    name: SharedString,
    is_verified: bool,
    // The handle, and the number of subscribers.
    lines: [Option<SharedString>; 2],
    picture: Option<ImageSource>,
    // Nothing where YouTube has no button for it.
    button: Option<(Entity<SubscribeButton>, Subscription)>,
}

impl ChannelCard {
    pub fn new<T: EventEmitter<PageEvent>>(found: FoundChannel, cx: &mut Context<T>) -> Self {
        let (id, name) = (SharedString::from(found.id), SharedString::from(found.name));
        let button = found.subscription.map(|subscription| {
            let (id, name) = (id.clone(), name.clone());
            let button =
                cx.new(|cx| SubscribeButton::new(id, name, subscription.is_on, subscription.bell, Shape::Small, cx));
            let events = cx.subscribe(&button, |_, _, event: &PageEvent, cx| cx.emit(event.clone()));
            (button, events)
        });
        let mut parts = found.details.iter().flat_map(|details| details.split(SENT_DOT));
        let lines = [parts.next(), parts.next()].map(|part| part.map(|part| part.to_owned().into()));
        Self { id, name, is_verified: found.is_verified, lines, picture: found.avatar.map(Into::into), button }
    }

    pub fn view(&self, index: usize, theme: &Theme) -> Stateful<Div> {
        let line = |text: SharedString| {
            div().truncate().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(text)
        };
        let name = div().min_w_0().truncate().text_size(px(16.0)).line_height(px(22.0)).font_weight(FontWeight::MEDIUM);
        let words = div()
            .flex_1()
            .map(|words| if are_large() { words.min_w(px(LEAST_WORDS)) } else { words.min_w_0() })
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(name.child(self.name.clone()))
                    .when(self.is_verified, |name| name.child(Icon::Verified.view(14.0, theme.text_secondary))),
            )
            .children(self.lines.iter().flatten().cloned().map(line));
        div()
            .id(("channel", index))
            .role(Role::Button)
            .aria_label(self.name.clone())
            .w_full()
            .tall(ROW)
            .px(px(SIDE))
            .flex()
            .when(are_large(), |row| row.flex_wrap().py_3())
            .items_center()
            .gap(px(SIDE))
            .ripples(theme)
            .child(avatar(self.picture.clone(), PICTURE, theme))
            .child(words)
            .children(self.button.as_ref().map(|(button, _)| button.clone()))
    }
}
