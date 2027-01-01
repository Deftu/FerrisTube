use std::path::Path;

use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, ElementId, FontWeight, Role, SharedString, Stateful, Toggled, div, px, transparent_black,
};

use super::SettingsPage;
use super::options::INACTIVE;
use crate::form::{focusable, switch_track};
use crate::streamer::covers;
use crate::theme::Theme;

pub fn heading(name: &'static str, description: Option<&'static str>, theme: &Theme) -> Div {
    div()
        .pt_6()
        .pb_2()
        .child(div().text_size(px(16.0)).line_height(px(22.0)).font_weight(FontWeight::MEDIUM).child(name))
        .children(description.map(|text| small(text, theme)))
}

pub fn card(theme: &Theme) -> Div {
    div().p_1().rounded(px(12.0)).border_1().border_color(theme.outline)
}

// A row that does nothing by itself. Its control goes in as a child.
pub fn row(
    id: impl Into<ElementId>,
    name: &'static str,
    description: Option<&'static str>,
    theme: &Theme,
) -> Stateful<Div> {
    told_row(id, name, description.map(Into::into), theme)
}

// The same with a description that changes.
pub fn told_row(
    id: impl Into<ElementId>,
    name: &'static str,
    description: Option<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    fill(div().id(id).border_2().border_color(transparent_black()), name.into(), description, theme)
}

pub fn small(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(text.into())
}

fn fill(base: Stateful<Div>, name: SharedString, description: Option<SharedString>, theme: &Theme) -> Stateful<Div> {
    base.relative()
        .w_full()
        .min_h(px(56.0))
        .px(px(14.0))
        .py_2()
        .flex()
        .items_center()
        .gap_6()
        .rounded(px(8.0))
        .child(div().flex_1().min_w_0().child(name).children(description.map(|text| small(text, theme))))
}

// A folder as others may see it. Its path often has the name of the person in it.
pub fn folder_label(folder: &Path, cx: &App) -> SharedString {
    if covers(Cover::Account, cx) {
        "The folder is hidden while Streamer mode is on.".into()
    } else {
        folder.display().to_string().into()
    }
}

// A row whose control only does something while another one is on. It keeps what was chosen.
pub fn dependent(row: impl IntoElement, is_active: bool) -> Div {
    div().relative().child(row).when(!is_active, |row| {
        row.opacity(INACTIVE).child(div().id("inactive").absolute().inset_0().block_mouse_except_scroll())
    })
}

impl SettingsPage {
    #[expect(clippy::too_many_arguments, reason = "everything a row shows")]
    pub(super) fn switch_row(
        &self,
        id: &'static str,
        name: impl Into<SharedString>,
        description: Option<&'static str>,
        is_on: bool,
        is_active: bool,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let hover = theme.chip;
        let name = name.into();
        let base = self.reachable(focusable(id, theme), id, is_active);
        let row = fill(base, name.clone(), description.map(Into::into), theme)
            .role(Role::Switch)
            .aria_label(name)
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .hover(move |style| style.bg(hover))
            .child(switch_track(is_on, theme));
        self.marked(row, id, theme, cx)
    }
}
