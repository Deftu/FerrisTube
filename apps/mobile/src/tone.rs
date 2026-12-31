use ferristube_ui::theme::Theme;
use gpui::{App, Context, Hsla, RenderImage, Window, hsla};

// Less than this is as good as grey.
const LEAST: f32 = 0.06;

// The color of a picture, without how bright it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    hue: f32,
    strength: f32,
}

impl Tone {
    fn of(image: &RenderImage) -> Option<Self> {
        let color = image.average_color()?;
        (color.s > LEAST).then_some(Self { hue: color.h, strength: color.s })
    }

    // As bright as `light`, and no more vivid than `most`.
    pub fn at(self, light: f32, most: f32) -> Hsla {
        hsla(self.hue, self.strength.min(most), light, 1.0)
    }
}

pub fn is_light(theme: &Theme) -> bool {
    theme.background.r > 0.5
}

// For `Img::on_image`: tells the view once the picture has another tone than the one that it knows.
pub fn on_tone<T: 'static>(
    known: Option<Tone>,
    set: fn(&mut T, Option<Tone>, &mut Context<T>),
    cx: &Context<T>,
) -> impl Fn(&RenderImage, &mut Window, &mut App) + use<T> {
    let view = cx.weak_entity();
    move |image, window, cx| {
        let tone = Tone::of(image);
        if tone != known {
            let view = view.clone();
            window.defer(cx, move |_, cx| {
                let _ = view.update(cx, |view, cx| set(view, tone, cx));
            });
        }
    }
}
