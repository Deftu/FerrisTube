use ferristube_look::fonts::Headline;
use ferristube_look::icons::Icon;
use ferristube_look::theme::Theme;
use ferristube_setup_sys::Opening;
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, Pixels, Role, SharedString, Stateful, Window, WindowControlArea, div, img,
    px, size,
};

use super::{Light, SetupWindow, fitting, room};
use crate::colors::Colors;
use crate::deed::Deed;
use crate::light::light;
use crate::page::{Page, Stage};
use crate::parts::{button, button_height, checkbox, close_cross, folder_row, link, spoken_text};
use crate::words::spoken;

const LICENSE: &str = "https://github.com/Deftu/FerrisTube/blob/main/LICENSE";

const PADDING: f32 = 24.0;
const PADDING_BELOW: f32 = 20.0;
const LOGO: f32 = 36.0;
// Above the title, at least.
const ROOM: f32 = 48.0;
const TITLE: f32 = 34.0;
const TITLE_LINE: f32 = 38.0;
const TEXT: f32 = 14.0;
const LINE: f32 = 20.0;
const GAP: f32 = 6.0;
// The part at the top that moves the window.
const GRIP: f32 = 60.0;

impl SetupWindow {
    fn render_light(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.desk.contrast.is_some() {
            return None;
        }
        let (size, scale, background) = (window.viewport_size(), window.scale_factor(), self.colors.theme.background);
        let fits = |light: &Light| light.size == size && light.scale == scale && light.background == background;
        if !self.light.as_ref().is_some_and(fits) {
            let image = light(size.to_device_pixels(scale), background);
            if let Some(old) = self.light.replace(Light { size, scale, background, image }) {
                cx.drop_image(old.image, Some(window));
            }
        }
        let image = self.light.as_ref()?.image.clone();
        let strength = if cx.reduce_motion() { self.strength.target() } else { self.strength.value() };
        if self.strength.is_running() && !cx.reduce_motion() {
            window.request_animation_frame();
        }
        let pixels = image.size(0);
        let side = |pixels: i32| px(pixels as f32 / scale);
        let view = img(image).absolute().top_0().left_0().w(side(pixels.width.0)).h(side(pixels.height.0));
        Some(view.opacity(strength))
    }

    fn render_deeds(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let main = self.page.main();
        let buttons = self.page.deeds.iter().map(|&deed| {
            button(deed, main == Some(deed), self.desk.text_scale, self.words, &self.colors)
                .when(deed == Deed::Cancel, |button| button.track_focus(&self.cancel))
                .when(deed == Deed::Cancel && self.stage.is_question(), |button| button.aria_description(self.spoken()))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.act(deed, window, cx)))
        });
        buttons.collect()
    }

    // For a focus that isn't on the title.
    fn spoken(&self) -> SharedString {
        let text = self.page.text.as_deref().unwrap_or_default();
        format!("{} {text}", self.page.title).into()
    }

    fn render_choices(&self, cx: &Context<Self>) -> Vec<Div> {
        let (scale, words, colors) = (self.desk.text_scale, self.words, &self.colors);
        let row = || div().flex_none();
        match self.stage {
            Stage::Install => {
                let change = link("change-folder", words.change_folder, colors)
                    .role(Role::Button)
                    .mx_0()
                    .on_click(cx.listener(|this, _, window, cx| this.choose_folder(window, cx)));
                let shortcut =
                    checkbox("desktop-shortcut", words.desktop_shortcut.into(), self.desktop_shortcut, scale, colors)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.desktop_shortcut = !this.desktop_shortcut;
                            cx.notify();
                        }));
                let found = self.choices.found.clone().map(|text| {
                    let delete = link("delete-found", self.words.delete_found, colors)
                        .role(Role::Button)
                        .on_click(cx.listener(|this, _, window, cx| this.act(Deed::AskToDelete, window, cx)));
                    row()
                        .flex()
                        .flex_wrap()
                        .gap_x_1()
                        .text_color(colors.theme.text_secondary)
                        .child(spoken_text("found", text))
                        .child(delete)
                });
                let folder = folder_row(self.folder_text.clone(), change, colors);
                [folder, row().child(shortcut)].into_iter().chain(found).collect()
            }
            Stage::Remove => {
                let settings = self.choices.settings.clone().map(|label| {
                    checkbox("delete-settings", label, self.asked.settings, scale, colors).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.asked.settings = !this.asked.settings;
                            cx.notify();
                        },
                    ))
                });
                let videos = self.choices.videos.clone().map(|label| {
                    checkbox("delete-videos", label, self.asked.videos, scale, colors).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.asked.videos = !this.asked.videos;
                            cx.notify();
                        },
                    ))
                });
                let boxes = settings.into_iter().chain(videos).map(|choice| row().child(choice));
                boxes.chain(quiet_lines(&self.choices.lines, colors)).collect()
            }
            _ => quiet_lines(&self.page.lines, colors).collect(),
        }
    }

    fn render_foot(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        // So that the bar stays where it is when the button goes.
        let has_buttons = !matches!(self.opening, Opening::Update { .. }) || !self.page.deeds.is_empty();
        let row = div().flex_1().flex().flex_wrap().gap_x_1().text_color(theme.text_secondary);
        let row = if self.stage == Stage::Install {
            let license = link("license", self.words.license, &self.colors).on_click(|_, _, cx| cx.open_url(LICENSE));
            row.items_center().child(spoken_text("free-software", self.words.free_software.into())).child(license)
        } else {
            row.when(!self.state.is_empty(), |row| row.child(spoken_text("state", self.state.clone())))
        };
        let deeds = self.render_deeds(cx);
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_3()
            .gap_y_2()
            .when(has_buttons, |foot| foot.min_h(px(button_height(self.desk.text_scale))))
            .child(row)
            .when(!deeds.is_empty(), |foot| foot.child(div().flex().flex_wrap().justify_end().gap_2().children(deeds)))
    }

    fn render_page(&self, opacity: f32, cx: &Context<Self>) -> Div {
        let (page, theme, scale) = (&self.page, &self.colors.theme, self.desk.text_scale);
        let text = self.note.clone().or_else(|| page.text.clone());
        let title = div()
            .id("title")
            .role(Role::Heading)
            .aria_label(page.title.clone())
            .when(text.is_some() || !page.lines.is_empty(), |title| title.aria_description(described(&text, page)))
            .track_focus(&self.title)
            .flex_none()
            .headline()
            .text_size(px(TITLE))
            .line_height(px(TITLE_LINE))
            .opacity(opacity)
            .child(page.title.clone());
        let text =
            text.map(|text| spoken_text("text", text).flex_none().opacity(opacity).text_color(theme.text_secondary));
        let choices = self.render_choices(cx).into_iter().map(|choice| choice.opacity(opacity));
        let percent = f64::from(self.bar.percent());
        let bar = div()
            .id("progress")
            // Before and after the work, it's only a picture.
            .when(matches!(self.stage, Stage::Working { .. }), |bar| {
                bar.role(Role::ProgressIndicator)
                    .aria_label(page.title.clone())
                    .aria_numeric_value(percent)
                    .aria_min_numeric_value(0.0)
                    .aria_max_numeric_value(100.0)
            })
            .flex_none()
            .mt(px(12.0))
            .mb(px(10.0))
            .child(self.bar.view(scale, theme, self.colors.contrast.is_some()));
        div()
            .min_h_full()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .px(px(PADDING))
            .pt(px(PADDING))
            .pb(px(PADDING_BELOW))
            .child(Icon::Logo.view(LOGO * scale.sqrt(), self.colors.logo(page.is_gone)))
            .child(div().flex_1().min_h(px(ROOM)))
            .child(title)
            .children(text)
            .children(choices)
            .child(bar)
            .child(self.render_foot(theme, cx))
    }
}

impl Render for SetupWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.go_on(window, cx);
        let light = self.render_light(window, cx);
        let opacity = self.entrance.follow(window, cx);
        let theme = &self.colors.theme;
        // In the middle of an update, there's nothing sensible to close.
        let can_close = !matches!(self.stage, Stage::Working { can_cancel: false, .. }) && !self.is_cancelling;
        let cross = can_close.then(|| close_cross(self.symbols, self.words.close_button, window, &self.colors));
        let page = div()
            .on_children_prepainted(grow)
            .id("page")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .child(self.render_page(opacity, cx));
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme.background)
            .font_family(theme.font.clone())
            .text_color(theme.text)
            .text_size(px(TEXT))
            .line_height(px(LINE))
            .on_key_down(cx.listener(Self::on_key))
            .children(light)
            .child(div().absolute().top_0().left_0().w_full().h(px(GRIP)).window_control_area(WindowControlArea::Drag))
            .child(page)
            .children(cross)
    }
}

fn quiet_lines<'a>(lines: &'a [SharedString], colors: &'a Colors) -> impl Iterator<Item = Div> + 'a {
    lines.iter().enumerate().map(|(index, line)| {
        let line = spoken_text(("line", index), line.clone()).text_color(colors.theme.text_secondary);
        div().flex_none().child(line)
    })
}

fn described(text: &Option<SharedString>, page: &Page) -> SharedString {
    match (text, page.lines.as_slice()) {
        (Some(text), []) => text.clone(),
        (text, lines) => {
            let all: Vec<_> = text.iter().chain(lines).map(AsRef::as_ref).collect();
            spoken(&all.join(" ").into())
        }
    }
}

// Long words and large text need more height. What doesn't fit on the screen can be scrolled to.
fn grow(children: Vec<Bounds<Pixels>>, window: &mut Window, cx: &mut App) {
    let Some(page) = children.first() else { return };
    let view = window.viewport_size();
    let wanted = fitting(size(view.width, page.size.height.ceil()), room(window, cx));
    if wanted.height > view.height + px(0.5) {
        window.resize(wanted);
    }
}
