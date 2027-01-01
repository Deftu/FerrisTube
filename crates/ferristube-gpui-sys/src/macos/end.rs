use std::cell::Cell;
use std::future::ready;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use gpui::{App, Application};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationWillTerminateNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};

// Runs the app, and `end` once its windows are gone and everybody has heard of the exit. The system ends the program
// without ever coming back from `Application::run`, whether the app quits by itself, from the Dock or as the person
// signs out.
pub fn run_until_end(app: Application, start: impl FnOnce(&mut App) + 'static, end: impl FnOnce() + 'static) {
    let end = Rc::new(Cell::new(Some(end)));
    let last = end.clone();
    app.run(move |cx| {
        let has_quit = Rc::new(Cell::new(false));
        let quits = has_quit.clone();
        cx.on_app_quit(move |_| {
            quits.set(true);
            ready(())
        })
        .detach();
        let ends = RcBlock::new(move |notification: NonNull<NSNotification>| {
            let Some(end) = last.take() else { return };
            // SAFETY: the center passes a notification that lives for the whole call.
            leave(unsafe { notification.as_ref() }, has_quit.get());
            end();
        });
        // SAFETY: a constant of AppKit. Without a queue, the block runs on the thread that posts it, which is the main
        // one, where all that it holds belongs. The center copies it and keeps it until the program is gone.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSApplicationWillTerminateNotification),
                None,
                None,
                &ends,
            )
        };
        start(cx);
    });
    if let Some(end) = end.take() {
        end();
    }
}

fn leave(notification: &NSNotification, has_quit: bool) {
    let Some(thread) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(thread);
    // Nobody promises that GPUI hears of it first.
    if !has_quit && let Some(delegate) = app.delegate() {
        delegate.applicationWillTerminate(notification);
    }
    // GPUI closes its windows in the next turn of the main loop, which never comes.
    for window in app.windows() {
        window.orderOut(None);
    }
    // Takes the icon out of the Dock, where it would look as if the app hangs.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}
