use crate::{
    App, Bounds, FileDropEvent, Pixels, PlatformInput, Point, ScrollDelta, Size, Window, size,
};

/// The size of everything in a window, on top of the display's own scale. The platform doesn't know
/// about it, so whatever goes there or comes from there is converted here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UiScale(pub f32);

impl UiScale {
    pub fn is_one(self) -> bool {
        self.0 == 1.
    }

    pub fn point_from_platform(self, at: Point<Pixels>) -> Point<Pixels> {
        if self.is_one() { at } else { at / self.0 }
    }

    pub fn size_from_platform(self, size: Size<Pixels>) -> Size<Pixels> {
        if self.is_one() {
            size
        } else {
            size.map(|side| side / self.0)
        }
    }

    pub fn point_to_platform(self, at: Point<Pixels>) -> Point<Pixels> {
        at * self.0
    }

    pub fn size_to_platform(self, area: Size<Pixels>) -> Size<Pixels> {
        size(area.width * self.0, area.height * self.0)
    }

    pub fn bounds_to_platform(self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds {
            origin: self.point_to_platform(bounds.origin),
            size: self.size_to_platform(bounds.size),
        }
    }

    pub fn input_from_platform(self, mut input: PlatformInput) -> PlatformInput {
        if self.is_one() {
            return input;
        }
        let position = match &mut input {
            PlatformInput::MouseDown(event) => &mut event.position,
            PlatformInput::MouseUp(event) => &mut event.position,
            PlatformInput::MouseMove(event) => &mut event.position,
            PlatformInput::MousePressure(event) => &mut event.position,
            PlatformInput::MouseExited(event) => &mut event.position,
            PlatformInput::Pinch(event) => &mut event.position,
            PlatformInput::Scroll(event) => {
                if let ScrollDelta::Pixels(delta) = &mut event.delta {
                    *delta = self.point_from_platform(*delta);
                }
                &mut event.position
            }
            PlatformInput::Touch(event) => {
                if let Some(predicted) = &mut event.predicted_position {
                    *predicted = self.point_from_platform(*predicted);
                }
                &mut event.position
            }
            PlatformInput::FileDrop(
                FileDropEvent::Entered { position, .. }
                | FileDropEvent::Pending { position }
                | FileDropEvent::Submit { position },
            ) => position,
            _ => return input,
        };
        *position = self.point_from_platform(*position);
        input
    }
}

impl Window {
    /// The size of everything in this window, where 1 is the display's own scale.
    pub fn ui_scale(&self) -> f32 {
        self.ui_scale.0
    }

    /// Makes everything in this window larger or smaller, like zooming a web page. It's a part of
    /// [`Window::scale_factor`], and [`Window::viewport_size`] and the mouse follow it.
    /// [`Window::bounds`] doesn't, because it's about the screen.
    pub fn set_ui_scale(&mut self, scale: f32, cx: &mut App) {
        if scale > 0. && self.ui_scale.0 != scale {
            self.ui_scale = UiScale(scale);
            self.bounds_changed(cx);
        }
    }
}
