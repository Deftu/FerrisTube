use gpui::{BoxShadow, Hsla, Styled, px};

const SOFTNESS: f32 = 16.0;

// The page's own colour behind text, which the ambient light could make hard to read. Nothing without a glow.
#[derive(Clone, Copy)]
pub struct Shade(pub Option<Hsla>);

impl Shade {
    // For text that lies on the page itself.
    pub fn soft<E: Styled>(self, element: E) -> E {
        self.behind(element.rounded(px(SOFTNESS / 2.0)), SOFTNESS)
    }

    // For a box with an edge of its own.
    pub fn flat<E: Styled>(self, element: E) -> E {
        self.behind(element, 0.0)
    }

    fn behind<E: Styled>(self, element: E, blur: f32) -> E {
        match self.0 {
            Some(color) => {
                let shadow = BoxShadow::new(px(0.0), px(0.0), color).blur_radius(px(blur));
                element.shadow(vec![shadow.showing_backdrop()])
            }
            None => element,
        }
    }
}
