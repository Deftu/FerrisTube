// Written for FerrisTube. See PATCHES.md.
use gpui::TextSizes;
use objc2_ui_kit::{
    UIFontMetrics, UIFontTextStyle, UIFontTextStyleBody, UIFontTextStyleCaption1,
    UIFontTextStyleLargeTitle, UIFontTextStyleTitle2, UITraitCollection,
};

/// With Apple's accessibility sizes, small text gets more than three times as large. No layout for a phone holds that,
/// so it ends where Android's largest size does.
const LARGEST: f64 = 2.;

/// Of the text that people read most.
const BODY: f64 = 17.;

/// What becomes of text in each size, as Apple's own apps do it: headings grow less than small text.
pub(super) fn text_sizes(traits: Option<&UITraitCollection>) -> TextSizes {
    let mut before = 0_f32;
    TextSizes::new(TextSizes::SAMPLES.map(|sample| {
        // What was smaller than something else never gets larger than it.
        before = before.max(scaled(f64::from(sample), traits) as f32);
        before
    }))
}

pub(super) fn text_scale_factor(traits: Option<&UITraitCollection>) -> f32 {
    (scaled(BODY, traits) / BODY) as f32
}

fn scaled(size: f64, traits: Option<&UITraitCollection>) -> f64 {
    let metrics = UIFontMetrics::metricsForTextStyle(style(size));
    metrics
        .scaledValueForValue_compatibleWithTraitCollection(size, traits)
        .min(size * LARGEST)
}

fn style(size: f64) -> &'static UIFontTextStyle {
    // SAFETY: constants of UIKit.
    unsafe {
        if size <= 12. {
            UIFontTextStyleCaption1
        } else if size < 20. {
            UIFontTextStyleBody
        } else if size < 28. {
            UIFontTextStyleTitle2
        } else {
            UIFontTextStyleLargeTitle
        }
    }
}
