use std::mem::take;
use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, Message, available};
use objc2_background_tasks::{
    BGContinuedProcessingTask, BGContinuedProcessingTaskRequest, BGContinuedProcessingTaskRequestSubmissionStrategy,
    BGTask, BGTaskScheduler,
};
use objc2_foundation::{NSArray, NSBundle, NSProgressReporting, NSString};
use objc2_ui_kit::{UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid};

use super::{KEEPER, tell, with_keeper};
use crate::{DownloadNotice, DownloadPress};

const NAME: &str = "Downloads";
// Where `Info.plist` names what the app may do in the background.
const PERMITTED: &str = "BGTaskSchedulerPermittedIdentifiers";
const ENDING: &str = ".downloads";
// For the downloads to stop properly, once iOS says that the time is over.
const FAREWELL: Duration = Duration::from_secs(1);

// Keeps the app running while something downloads and nobody sees it.
pub struct Keeper {
    // What iOS 26 and later show, and let run for as long as it goes on.
    task: Option<Retained<BGContinuedProcessingTask>>,
    // Every version gives this, for about half a minute.
    grace: Option<UIBackgroundTaskIdentifier>,
    // Refused ones aren't asked for again until the next downloads.
    has_asked: bool,
    // Under which name iOS knows the task. Nothing until the first downloads.
    id: Option<Retained<NSString>>,
    last: Option<DownloadNotice>,
}

impl Keeper {
    pub const NEW: Self = Self { task: None, grace: None, has_asked: false, id: None, last: None };

    pub fn keep(&mut self, notice: &DownloadNotice, main: MainThreadMarker) {
        self.last = Some(notice.clone());
        if self.task.is_some() {
            return self.show();
        }
        if self.grace.is_none() {
            self.grace = begin_grace(main);
        }
        if !self.has_asked {
            self.has_asked = true;
            self.ask(notice);
        }
    }

    pub fn end(&mut self, main: MainThreadMarker) {
        self.last = None;
        self.finish(true, main);
        if take(&mut self.has_asked)
            && let Some(id) = &self.id
        {
            // SAFETY: it has no conditions. One that never began may still wait for its turn.
            unsafe { BGTaskScheduler::sharedScheduler().cancelTaskRequestWithIdentifier(id) };
        }
    }

    fn finish(&mut self, is_success: bool, main: MainThreadMarker) {
        if let Some(task) = self.task.take() {
            // SAFETY: it has no conditions.
            unsafe { task.setTaskCompletedWithSuccess(is_success) };
        }
        if let Some(grace) = self.grace.take() {
            UIApplication::sharedApplication(main).endBackgroundTask(grace);
        }
    }

    fn show(&self) {
        let (Some(task), Some(DownloadNotice { title, text, percent, .. })) = (&self.task, &self.last) else { return };
        let progress = task.progress();
        progress.setTotalUnitCount(100);
        progress.setCompletedUnitCount(i64::from(percent.unwrap_or(0)));
        // SAFETY: it has no conditions.
        unsafe { task.updateTitle_subtitle(&NSString::from_str(title), &NSString::from_str(text)) };
    }

    fn ask(&mut self, notice: &DownloadNotice) {
        // Before, iOS has nothing that goes on for longer than the grace.
        if !available!(ios = 26.0) {
            return;
        }
        if self.id.is_none() {
            self.id = register();
        }
        let Some(id) = &self.id else {
            log::warn!("iOS doesn't let the downloads go on in the background");
            return;
        };
        // SAFETY: the class is there, and none of them has any other conditions.
        let asked = unsafe {
            let request = BGContinuedProcessingTaskRequest::initWithIdentifier_title_subtitle(
                BGContinuedProcessingTaskRequest::alloc(),
                id,
                &NSString::from_str(&notice.title),
                &NSString::from_str(&notice.text),
            );
            request.setStrategy(BGContinuedProcessingTaskRequestSubmissionStrategy::Fail);
            BGTaskScheduler::sharedScheduler().submitTaskRequest_error(&request)
        };
        if let Err(error) = asked {
            log::warn!("the downloads only go on for a moment in the background: {}", error.localizedDescription());
        }
    }

    fn begin(&mut self, task: Retained<BGContinuedProcessingTask>, main: MainThreadMarker) {
        self.finish(true, main);
        if self.last.is_none() {
            // SAFETY: it has no conditions. The downloads were faster than iOS.
            return unsafe { task.setTaskCompletedWithSuccess(true) };
        }
        let over = RcBlock::new(say_farewell);
        // SAFETY: the block can run on any thread.
        unsafe { task.setExpirationHandler(Some(&over)) };
        self.task = Some(task);
        self.show();
    }
}

// Also when the person ends it where iOS shows it.
fn say_farewell() {
    tell(DownloadPress::Stopped);
    let finish = || {
        with_keeper(|keeper, main| {
            keeper.last = None;
            keeper.has_asked = false;
            keeper.finish(false, main);
        });
    };
    let when = DispatchTime::try_from(FAREWELL);
    if !when.is_ok_and(|when| DispatchQueue::main().after(when, finish).is_ok()) {
        finish();
    }
}

fn begin_grace(main: MainThreadMarker) -> Option<UIBackgroundTaskIdentifier> {
    let over = RcBlock::new(say_farewell);
    let grace = UIApplication::sharedApplication(main)
        .beginBackgroundTaskWithName_expirationHandler(Some(&NSString::from_str(NAME)), Some(&over));
    // SAFETY: it's a constant of the framework.
    (grace != unsafe { UIBackgroundTaskInvalid }).then_some(grace)
}

// Once for each start of the app, or iOS ends it.
fn register() -> Option<Retained<NSString>> {
    let permitted = NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str(PERMITTED))?;
    let permitted = permitted.downcast::<NSArray>().ok()?;
    let id =
        permitted.iter().filter_map(|id| id.downcast::<NSString>().ok()).find(|id| id.to_string().ends_with(ENDING))?;
    let launched = RcBlock::new(|task: NonNull<BGTask>| {
        // SAFETY: the system passes a task that lives until the call is over.
        let task = unsafe { task.as_ref() }.retain();
        // It's on the main queue, as asked for.
        let Some(main) = MainThreadMarker::new() else { return };
        if let Ok(task) = task.downcast::<BGContinuedProcessingTask>() {
            KEEPER.with_borrow_mut(|keeper| keeper.begin(task, main));
        }
    });
    // SAFETY: the block has the type that the system documents, and only runs on the main queue.
    let is_registered = unsafe {
        BGTaskScheduler::sharedScheduler().registerForTaskWithIdentifier_usingQueue_launchHandler(
            &id,
            Some(DispatchQueue::main()),
            &launched,
        )
    };
    is_registered.then_some(id)
}
