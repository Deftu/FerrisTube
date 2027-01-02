use ferristube_text as text;
use ferristube_ui::theme::{black, white};
use ferristube_ui::{FilmPicture, Picture, Sheets};
use gpui::prelude::*;
use gpui::{App, Context, Corners, Div, FontWeight, Pixels, SharedString, Window, canvas, div, px};

use super::Player;
use crate::letters::{Grows, around};
use crate::user_extensions::UserExtensions;

// The one that shows and its neighbours.
const MAX_SHEETS: usize = 3;
// The ones of a whole row of pictures, and their neighbours.
const MAX_FILM_SHEETS: usize = 6;
// All guessed, like where it is over the bar.
const WIDTH: f32 = 160.0;
const RADIUS: f32 = 8.0;
const OVER_BAR: f32 = 28.0;
const TIME: f32 = 24.0;
const GAP: f32 = 4.0;

// What the video shows where the finger is.
#[derive(Default)]
pub struct Preview {
    sheets: Sheets,
    picture: Option<Picture>,
    aspect: f32,
}

impl Player {
    // Sheets only load while a finger seeks.
    pub(super) fn load_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.content.as_ref().map(|content| content.found.clone());
        let Some((time, found)) = self.sought.zip(found) else {
            if !self.preview.sheets.is_empty() {
                self.preview.picture = None;
                self.preview.sheets.begin();
                self.preview.sheets.trim(0, window, cx);
            }
            return;
        };
        let Some(storyboard) = &found.storyboard else { return };
        if let Some(film) = self.film().filter(|_| self.is_precise()) {
            self.preview.sheets.begin();
            let mut pictures = self.precise.pictures.borrow_mut();
            pictures.clear();
            let width = f32::from(self.place.whole(self.space(window)).size.width);
            for time in film.times(time, width).take_while(|time| *time < found.duration) {
                let tile = storyboard.tile(time, u32::MAX);
                let picture = tile.and_then(|tile| self.preview.sheets.picture(&tile, window, cx)).flatten();
                pictures.push(FilmPicture { time, picture });
            }
            for address in storyboard.neighbours(time, u32::MAX).into_iter().flatten() {
                self.preview.sheets.get(address, window, cx);
            }
            return self.preview.sheets.trim(MAX_FILM_SHEETS, window, cx);
        }
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a small number")]
        let width = (WIDTH * window.scale_factor()) as u32;
        let Some(tile) = storyboard.tile(time, width) else { return };
        self.preview.sheets.begin();
        #[expect(clippy::cast_precision_loss, reason = "a picture isn't that large")]
        let aspect = tile.width as f32 / tile.height.max(1) as f32;
        self.preview.aspect = aspect;
        if let Some(picture) = self.preview.sheets.picture(&tile, window, cx) {
            self.preview.picture = picture;
            for address in storyboard.neighbours(time, width).into_iter().flatten() {
                self.preview.sheets.get(address, window, cx);
            }
        }
        self.preview.sheets.trim(MAX_SHEETS, window, cx);
    }

    // Over the finger, within the bar's `width`. The time is below it.
    pub(super) fn render_preview(&self, width: Pixels, cx: &App) -> Option<Div> {
        // The row of pictures takes its place.
        let time = self.sought.filter(|_| !self.is_precise())?;
        let share = self.share_of(time);
        let left = (width * share - px(WIDTH / 2.0)).min(width - px(WIDTH)).max(px(0.0));
        let label = |text: SharedString| {
            div()
                .tall(TIME)
                .px_3()
                .flex()
                .items_center()
                .rounded_full()
                .bg(black(0.7))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .child(text)
        };
        let above = self.preview.picture.as_ref().map_or(0.0, |_| WIDTH / self.preview.aspect.max(0.1) + GAP);
        // Only a video with pictures has it.
        let hint = (!self.is_back && self.film().is_some()).then(|| {
            let place = div().absolute().left_0().w_full().bottom(px(around(TIME, 13.0) + above + GAP));
            place
                .flex()
                .justify_center()
                .opacity(self.grip.value())
                .child(label(text::player::PRECISE_HINT.get().into()))
        });
        let picture = self.preview.picture.clone().map(|picture| {
            let corners = Corners::all(px(RADIUS));
            div()
                .w_full()
                .h(px(WIDTH / self.preview.aspect.max(0.1)))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(white(0.8))
                .child(
                    canvas(|_, _, _| (), move |area, (), window, _| picture.paint(area, corners, window)).size_full(),
                )
        });
        // What an extension calls the place under the finger.
        let mark = UserExtensions::get(cx).mark_at(time, self.duration()).filter(|_| !self.is_back && !self.is_live());
        let mark = mark.map(|mark| div().min_w_0().truncate().text_color(white(0.7)).child(mark.clone()));
        let column = div().absolute().left(left).bottom_0().w(px(WIDTH)).flex().flex_col().items_center().gap(px(GAP));
        let column = column.children(picture).child(
            label(if self.is_back { text::player::RELEASE_TO_CANCEL.get().into() } else { self.times.place.clone() })
                .when_some(mark, |label, mark| label.max_w_full().gap_2().child(mark)),
        );
        Some(div().absolute().bottom(px(OVER_BAR)).w(width).child(column).children(hint))
    }
}
