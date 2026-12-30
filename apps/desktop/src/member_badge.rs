use ferristube_innertube::MemberBadge;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{App, Div, ElementId, ObjectFit, Stateful, div, img, px, rgb};

use crate::extensions::hides;
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const SIZE: f32 = 16.0;
// The website's green for members, on a dark and on a light page.
const MEMBER: [u32; 2] = [0x2ba640, 0x107516];

// Beside the name of someone who pays for the channel's membership.
pub fn member_badge(id: impl Into<ElementId>, badge: &MemberBadge, theme: &Theme, cx: &App) -> Option<Stateful<Div>> {
    if hides(Part::MemberBadges, cx) {
        return None;
    }
    let [dark, light] = MEMBER;
    let color = rgb(if theme.background.r < 0.5 { dark } else { light });
    let frame = div().id(id).size(px(SIZE)).flex_none().tooltip(tooltip(badge.label.clone()));
    Some(match &badge.picture {
        Some(picture) => frame.child(img(picture.clone()).size_full().object_fit(ObjectFit::Contain)),
        None => frame.child(Icon::Memberships.view(SIZE, color)),
    })
}
