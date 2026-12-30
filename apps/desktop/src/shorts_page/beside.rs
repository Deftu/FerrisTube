use std::time::{Duration, Instant};

use ferristube_gpui_sys::{Side, Standing, Widths, narrow_window, standing, widen_window};
use gpui::{Context, Window};

use super::ShortsPage;
use super::layout::{NARROWEST_BESIDE, WIDEST_PANEL, tall_width, wanted_panel};
use super::strip::STRIP;
use crate::player::Zoom;

// For the window to get its new size.
const GROWING: Duration = Duration::from_millis(500);

// The room that the tall window makes for the panel, which leaves the video where it is.
#[derive(Default)]
pub struct Beside {
    side: Option<Side>,
    // One try for each time the panel opens, or it would pop up while somebody moves the window.
    has_tried: bool,
    since: Option<Instant>,
    // What people made it, until they leave the mode.
    width: Option<f32>,
}

impl Beside {
    pub fn is_growing(&self) -> bool {
        self.side.is_some() && self.since.is_some_and(|since| since.elapsed() < GROWING)
    }
}

impl ShortsPage {
    // Changes the window along with the panel, and gives the side on which this frame has room for it. The page can
    // open and close it in many ways, so this belongs in every frame.
    pub(super) fn follow_panel(&mut self, window: &Window, cx: &Context<Self>) -> Option<Side> {
        let is_open = self.panel.presence.look(cx).is_some();
        let beside = &mut self.mode.as_mut()?.beside;
        if !is_open && beside.side.is_none() {
            beside.has_tried = false;
            return None;
        }
        if window.is_fullscreen() || Zoom::look(cx).is_some() {
            beside.has_tried = false;
            return beside.side;
        }
        let side = beside.side;
        match (standing(window), side) {
            (Standing::Fixed, _) => {
                beside.has_tried = false;
                return None;
            }
            (Standing::Free, None) if !beside.has_tried => {
                let view = window.viewport_size();
                let video = tall_width(view.width.into(), f32::from(view.height) - STRIP);
                let widths = Widths {
                    smallest: NARROWEST_BESIDE,
                    wanted: beside.width.unwrap_or_else(|| wanted_panel(video)),
                    largest: WIDEST_PANEL,
                };
                let first = if cx.direction().is_rtl() { Side::Left } else { Side::Right };
                beside.has_tried = true;
                beside.since = Some(Instant::now());
                beside.side = widen_window(window, widths, first, cx);
                return beside.side;
            }
            (Standing::Free, Some(_)) if !is_open => {
                let view = window.viewport_size();
                let width = f32::from(view.width);
                beside.width = Some(width - tall_width(width, f32::from(view.height) - STRIP));
                beside.side = None;
                narrow_window(window, cx);
            }
            _ => {}
        }
        side
    }
}
