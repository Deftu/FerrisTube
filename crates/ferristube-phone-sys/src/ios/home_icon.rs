use std::cell::RefCell;
use std::slice::Iter;
use std::time::Duration;

use anyhow::{Result, anyhow};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use ferristube_ios_sys::on_main;
use futures::channel::oneshot::{Receiver, Sender, channel};
use objc2::MainThreadMarker;
use objc2_foundation::{NSError, NSPOSIXErrorDomain, NSString};
use objc2_ui_kit::UIApplication;

use crate::HomeIcon;

// `EAGAIN`, which iOS 26 and later answer now and then without a reason. It can pass by itself.
const BUSY: isize = 35;
// Before each new try.
const PAUSES: [Duration; 4] =
    [Duration::from_millis(250), Duration::from_millis(500), Duration::from_millis(900), Duration::from_millis(1350)];

thread_local! {
    // On the main thread.
    static CHANGE: RefCell<Option<Change>> = const { RefCell::new(None) };
}

struct Change {
    icon: HomeIcon,
    answer: Sender<Result<()>>,
    pauses: Iter<'static, Duration>,
}

struct Refusal {
    is_passing: bool,
    reason: String,
}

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

// iOS shows a message of its own afterwards. While one change is on its way, any other is refused.
pub fn change_home_icon(icon: HomeIcon) -> Receiver<Result<()>> {
    let (answer, answered) = channel();
    on_main(move |main| {
        let is_free = CHANGE.with_borrow_mut(|change| {
            let is_free = change.is_none();
            if is_free {
                *change = Some(Change { icon, answer, pauses: PAUSES.iter() });
            }
            is_free
        });
        if is_free {
            ask(main);
        }
    });
    answered
}

fn ask(main: MainThreadMarker) {
    let Some(icon) = CHANGE.with_borrow(|change| change.as_ref().map(|change| change.icon)) else { return };
    let answered = RcBlock::new(|error: *mut NSError| {
        // SAFETY: it's a constant of the framework.
        let domain = unsafe { NSPOSIXErrorDomain };
        // SAFETY: the system passes an error that lives until the call is over, or nothing.
        let refusal = unsafe { error.as_ref() }.map(|error| Refusal {
            is_passing: error.code() == BUSY && *error.domain() == *domain,
            reason: error.localizedDescription().to_string(),
        });
        on_main(|_| judge(refusal));
    });
    let name = name(icon).map(NSString::from_str);
    UIApplication::sharedApplication(main).setAlternateIconName_completionHandler(name.as_deref(), Some(&answered));
}

fn judge(refusal: Option<Refusal>) {
    let Some(Refusal { is_passing, reason }) = refusal else { return finish(Ok(())) };
    let now = home_icon();
    // iOS 26 sometimes changes the icon and calls it a failure, as only its message didn't come.
    if CHANGE.with_borrow(|change| change.as_ref().is_some_and(|change| change.icon == now)) {
        log::info!("the icon has changed, although iOS says: {reason}");
        return finish(Ok(()));
    }
    let pause = CHANGE.with_borrow_mut(|change| change.as_mut().filter(|_| is_passing)?.pauses.next());
    let again = pause.and_then(|pause| DispatchTime::try_from(*pause).ok()).is_some_and(|when| {
        log::info!("iOS is asked for the icon again, after: {reason}");
        let again = || {
            if let Some(main) = MainThreadMarker::new() {
                ask(main);
            }
        };
        DispatchQueue::main().after(when, again).is_ok()
    });
    if !again {
        finish(Err(anyhow!("iOS keeps the icon: {reason}")));
    }
}

fn finish(result: Result<()>) {
    if let Some(change) = CHANGE.take() {
        let _ = change.answer.send(result);
    }
}
