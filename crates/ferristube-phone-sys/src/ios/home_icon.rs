use std::cell::Cell;

use anyhow::{Result, anyhow};
use block2::RcBlock;
use ferristube_ios_sys::on_main;
use futures::channel::oneshot::{Receiver, channel};
use objc2::MainThreadMarker;
use objc2_foundation::{NSError, NSString};
use objc2_ui_kit::UIApplication;

use crate::HomeIcon;

// What `Info.plist` calls them. The usual one has no name.
fn name(icon: HomeIcon) -> Option<&'static str> {
    match icon {
        HomeIcon::FerrisTube => None,
        HomeIcon::YouTube => Some("YouTube"),
        HomeIcon::ClassicTv => Some("ClassicTv"),
    }
}

pub fn changes_icon() -> bool {
    MainThreadMarker::new().is_some_and(|main| UIApplication::sharedApplication(main).supportsAlternateIcons())
}

pub fn home_icon() -> HomeIcon {
    let Some(main) = MainThreadMarker::new() else { return HomeIcon::default() };
    let now = UIApplication::sharedApplication(main).alternateIconName().map(|name| name.to_string());
    HomeIcon::ALL.into_iter().find(|icon| name(*icon) == now.as_deref()).unwrap_or_default()
}

// iOS shows a message of its own afterwards.
pub fn change_home_icon(icon: HomeIcon) -> Receiver<Result<()>> {
    let (answer, answered) = channel();
    on_main(move |main| {
        let answer = Cell::new(Some(answer));
        let changed = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: the system passes an error that lives until the call is over, or nothing.
            let result = match unsafe { error.as_ref() } {
                Some(error) => Err(anyhow!("iOS keeps the icon: {}", error.localizedDescription())),
                None => Ok(()),
            };
            if let Some(answer) = answer.take() {
                let _ = answer.send(result);
            }
        });
        let name = name(icon).map(NSString::from_str);
        UIApplication::sharedApplication(main).setAlternateIconName_completionHandler(name.as_deref(), Some(&changed));
    });
    answered
}
