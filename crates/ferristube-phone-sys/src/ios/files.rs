use std::cell::RefCell;
use std::fs::{copy, create_dir_all, metadata, remove_file};
use std::path::{Path, PathBuf};
use std::thread::spawn;

use anyhow::{Context, Result, anyhow, bail, ensure};
use ferristube_ios_sys::{Topic, happened, on_main, present};
use futures::channel::oneshot::{Receiver, Sender, channel};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSSearchPathDirectory, NSString, NSURL};
use objc2_ui_kit::{UIDocumentPickerDelegate, UIDocumentPickerViewController};
use objc2_uniform_type_identifiers::UTType;

use super::system_folder;

// `Info.plist` says what it is.
const KIND: &str = "dev.deftu.ferristube.extension";
const ENDING: &str = "ferristube";
// Larger than any extension may be.
const LARGEST: u64 = 64 << 20;

type Picked = Result<Option<PathBuf>>;

enum Answer {
    Picked(Sender<Picked>),
    Saved(Sender<Result<bool>>),
}

thread_local! {
    // On the main thread. The picker only holds it weakly.
    static OPEN: RefCell<Option<Retained<Choice>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<Answer>>]
    struct Choice;

    // SAFETY: it has no conditions.
    unsafe impl NSObjectProtocol for Choice {}

    // SAFETY: the methods have the types of the protocol.
    unsafe impl UIDocumentPickerDelegate for Choice {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, _: &UIDocumentPickerViewController, files: &NSArray<NSURL>) {
            let file = files.firstObject().and_then(|file| file.path()).map(|path| PathBuf::from(path.to_string()));
            match self.ivars().take() {
                Some(Answer::Picked(answer)) => drop(spawn(move || {
                    let _ = answer.send(file.map(|file| take_in(&file)).transpose());
                })),
                Some(Answer::Saved(answer)) => drop(answer.send(Ok(file.is_some()))),
                None => {}
            }
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn was_cancelled(&self, _: &UIDocumentPickerViewController) {
            self.give_up(None);
        }
    }
);

impl Choice {
    fn new(answer: Answer, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(RefCell::new(Some(answer)));
        // SAFETY: `init` is the initializer of `NSObject`.
        unsafe { msg_send![super(this), init] }
    }

    // Nothing was wrong if there is no reason.
    fn give_up(&self, why: Option<&'static str>) {
        match self.ivars().take() {
            Some(Answer::Picked(answer)) => drop(answer.send(why.map_or(Ok(None), |why| Err(anyhow!(why))))),
            Some(Answer::Saved(answer)) => drop(answer.send(why.map_or(Ok(false), |why| Err(anyhow!(why))))),
            None => {}
        }
    }
}

pub fn pick_file() -> Receiver<Picked> {
    let (answer, answered) = channel();
    on_main(move |main| {
        let choice = Choice::new(Answer::Picked(answer), main);
        let kinds = NSArray::from_retained_slice(&[UTType::exportedTypeWithIdentifier(&NSString::from_str(KIND))]);
        let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
            UIDocumentPickerViewController::alloc(main),
            &kinds,
            true,
        );
        show(&picker, choice, main);
    });
    answered
}

// Lets the person put a copy of this file where they want.
pub fn save_file(file: &Path, _: &str) -> Receiver<Result<bool>> {
    let (answer, answered) = channel();
    let file = file.to_string_lossy().into_owned();
    on_main(move |main| {
        let choice = Choice::new(Answer::Saved(answer), main);
        let files = NSArray::from_retained_slice(&[NSURL::fileURLWithPath(&NSString::from_str(&file))]);
        let picker = UIDocumentPickerViewController::initForExportingURLs_asCopy(
            UIDocumentPickerViewController::alloc(main),
            &files,
            true,
        );
        show(&picker, choice, main);
    });
    answered
}

fn show(picker: &UIDocumentPickerViewController, choice: Retained<Choice>, main: MainThreadMarker) {
    picker.setDelegate(Some(ProtocolObject::from_ref(&*choice)));
    if !present(picker, main) {
        choice.give_up(Some("The file picker didn't open."));
    }
    if let Some(last) = OPEN.replace(Some(choice)) {
        last.give_up(None);
    }
}

// A link, or a file that another app hands over. Whoever listens gets the path of a copy, or a path that leads nowhere
// for a file that can't be taken.
pub fn open(address: String) {
    if !address.starts_with("file:") {
        return happened(Topic::Link, address);
    }
    let path = NSURL::URLWithString(&NSString::from_str(&address)).and_then(|address| address.path());
    let Some(path) = path.map(|path| PathBuf::from(path.to_string())) else { return };
    let copied = take_in(&path);
    forget_inbox(&path);
    happened(
        Topic::Link,
        match copied {
            Ok(copied) => copied.to_string_lossy().into_owned(),
            Err(error) => {
                log::warn!("a file from another app: {error:#}");
                format!("/{}", clean_name(&path))
            }
        },
    );
}

// The words of an error are for the person.
fn take_in(file: &Path) -> Result<PathBuf> {
    if file.extension().is_none_or(|ending| ending != ENDING) {
        bail!("This isn't a FerrisTube extension.");
    }
    let unreadable = "This file can't be read.";
    let size = metadata(file).context(unreadable)?.len();
    ensure!(size <= LARGEST, "This file is too large for an extension.");
    let folder = system_folder(NSSearchPathDirectory::CachesDirectory)?.join("received");
    create_dir_all(&folder).context(unreadable)?;
    let to = folder.join(clean_name(file));
    copy(file, &to).context(unreadable)?;
    Ok(to)
}

// The other app chooses it, so it can hold anything.
fn clean_name(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.chars().map(|letter| if letter.is_alphanumeric() || "._ -".contains(letter) { letter } else { '_' }).collect()
}

// Some apps have iOS put a copy among the app's own files, where nobody would ever clear it away.
fn forget_inbox(file: &Path) {
    let inbox = system_folder(NSSearchPathDirectory::DocumentDirectory).map(|folder| folder.join("Inbox"));
    let is_there = inbox.is_ok_and(|inbox| {
        let (Ok(inbox), Ok(file)) = (inbox.canonicalize(), file.canonicalize()) else { return false };
        file.starts_with(inbox)
    });
    if is_there && let Err(error) = remove_file(file) {
        log::warn!("a copy of a file stays: {error}");
    }
}
