use ferristube_player::Status;
use ferristube_tidy::Part;
use gpui::{App, FontWeight, SharedString, Window, px};

use super::controls::{BEFORE_VOLUME, GAP, PILL_SIDE, clock};
use super::layout::Layout;
use super::view::PlayerView;
use crate::extensions::hides;
use crate::user_extensions::UserExtensions;

// Around the time in its pill, and between it and what is left.
const TIME_SIDE: f32 = 32.0;
const BESIDE_TIME: f32 = 8.0;
// With the time behind the live edge.
const LIVE_BADGE: f32 = 124.0;
// Buttons get as narrow as this before one has to go.
const LEAST_BUTTON: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Autoplay,
    Screenshot,
    Captions,
    Extensions,
    Settings,
    Devices,
    PictureInPicture,
    Theater,
    Fullscreen,
}

// What gives way first. The settings menu, the right-click menu or a key still does the same. Settings and full screen
// always stay.
const LEAST_NEEDED: [Tool; 7] = [
    Tool::PictureInPicture,
    Tool::Autoplay,
    Tool::Devices,
    Tool::Theater,
    Tool::Extensions,
    Tool::Screenshot,
    Tool::Captions,
];

// What there is room for beside the time, or beside the volume slider in its place.
pub struct Row {
    pub layout: Layout,
    pub tools: Vec<Tool>,
    pub has_both: bool,
}

impl PlayerView {
    pub(super) fn fit_row(&self, status: &Status, layout: &Layout, window: &Window, cx: &App) -> Row {
        let mut tools = self.tools(window, cx);
        let room = layout.width - 2.0 * layout.side - GAP;
        let time = GAP + self.time_width(status, layout, window, cx);
        let slider = self.slider_room(cx);
        let has_neighbours = !self.is_ad() && !layout.is_narrow;
        let neighbours = if has_neighbours { 1 + usize::from(self.has_previous) } else { 0 };
        let left = 2.0 * layout.pill + GAP + BEFORE_VOLUME + if has_neighbours { GAP } else { 0.0 };
        let needed = |button: f32, count: usize| left + 2.0 * PILL_SIDE + button * (neighbours + count) as f32;
        let fits = |button: f32, count: usize| needed(button, count) + time.max(slider) <= room;

        let mut button = layout.button;
        // The size isn't known before the first frame.
        if layout.width > 0.0 && !fits(button, tools.len()) {
            button = button.min(LEAST_BUTTON);
            for tool in LEAST_NEEDED {
                if fits(button, tools.len()) {
                    break;
                }
                tools.retain(|other| *other != tool);
            }
        }
        let has_both = needed(button, tools.len()) + time + slider <= room;
        Row { layout: Layout { button, ..*layout }, tools, has_both }
    }

    fn tools(&self, window: &Window, cx: &App) -> Vec<Tool> {
        let is_ad = self.is_ad();
        let shown = |tool: &Tool| match tool {
            Tool::Autoplay => !is_ad && !hides(Part::AutoplaySwitch, cx),
            Tool::Screenshot => !is_ad && !hides(Part::ScreenshotButton, cx),
            Tool::Captions | Tool::Settings => !is_ad,
            Tool::Extensions => !is_ad && UserExtensions::get(cx).has_anything(),
            Tool::Devices => !hides(Part::DevicesButton, cx),
            Tool::Theater => !window.is_fullscreen() && !hides(Part::TheaterButton, cx),
            Tool::PictureInPicture | Tool::Fullscreen => true,
        };
        let all = [
            Tool::Autoplay,
            Tool::Extensions,
            Tool::Captions,
            Tool::Screenshot,
            Tool::Settings,
            Tool::Devices,
            Tool::PictureInPicture,
            Tool::Theater,
            Tool::Fullscreen,
        ];
        all.into_iter().filter(shown).collect()
    }

    // As wide as it gets while the video plays, so that no button comes and goes with a digit.
    fn time_width(&self, status: &Status, layout: &Layout, window: &Window, cx: &App) -> f32 {
        if self.is_live() {
            return LIVE_BADGE;
        }
        let measure = |text: String| {
            let text: String = text.chars().map(|char| if char.is_ascii_digit() { '0' } else { char }).collect();
            let text = SharedString::from(text);
            let mut run = window.text_style().to_run(text.len());
            run.font.weight = FontWeight::MEDIUM;
            f32::from(window.text_system().shape_line(text, px(layout.text), &[run], None).width).ceil()
        };
        let longest = clock(self.duration());
        let sign = if self.shows_time_left { "-" } else { "" };
        let (_, left) = self.time_text(status, layout, cx);
        let left = left.map_or(0.0, |left| BESIDE_TIME + measure(left));
        TIME_SIDE + measure(format!("{sign}{longest} / {longest}")) + left
    }
}
