use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    UIImpactFeedbackGenerator, UIImpactFeedbackStyle, UINotificationFeedbackGenerator, UINotificationFeedbackType,
    UISelectionFeedbackGenerator,
};

use crate::Haptic;

thread_local! {
    // Kept, so that a touch doesn't have to make them.
    static HANDS: OnceCell<Hands> = const { OnceCell::new() };
}

struct Hands {
    tick: Retained<UISelectionFeedbackGenerator>,
    light: Retained<UIImpactFeedbackGenerator>,
    firm: Retained<UIImpactFeedbackGenerator>,
    news: Retained<UINotificationFeedbackGenerator>,
}

impl Hands {
    fn new(main: MainThreadMarker) -> Self {
        #[expect(deprecated, reason = "what replaces it needs iOS 17.5")]
        let impact = |style| UIImpactFeedbackGenerator::initWithStyle(UIImpactFeedbackGenerator::alloc(main), style);
        Self {
            tick: UISelectionFeedbackGenerator::new(main),
            light: impact(UIImpactFeedbackStyle::Light),
            firm: impact(UIImpactFeedbackStyle::Medium),
            news: UINotificationFeedbackGenerator::new(main),
        }
    }
}

// iOS leaves them out if the person has turned them off.
pub fn haptic(haptic: Haptic) {
    let Some(main) = MainThreadMarker::new() else { return };
    HANDS.with(|hands| {
        let hands = hands.get_or_init(|| Hands::new(main));
        match haptic {
            Haptic::Tick => hands.tick.selectionChanged(),
            Haptic::LongPress => hands.firm.impactOccurred(),
            Haptic::Confirm => hands.light.impactOccurred(),
            Haptic::Reject => hands.news.notificationOccurred(UINotificationFeedbackType::Error),
        }
    });
}
