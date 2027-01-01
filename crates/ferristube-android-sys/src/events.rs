use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;

use anyhow::Result;
use jni::objects::{JClass, JString};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, NativeMethod};
use parking_lot::Mutex;

use crate::java::{class, with_env};

// Of each topic, while nobody listens yet.
const MOST_WAITING: usize = 16;

// The numbers are those of `Events.java`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    // A link or the path of a file, from another app.
    Link = 0,
    // The ID of a notification that was pressed.
    Notification = 1,
    // From the notification of what plays, a headset, or the system. The text says what to do, the number where to.
    Media = 2,
    // The number is 1 when the window became small, and 0 when it's back.
    PictureInPicture = 3,
    // The number is 0 without a connection, 1 for one that costs money, and 2 for any other.
    Network = 4,
    // From the notification of the downloads. The text says what was pressed, or that Android has ended it.
    Downloads = 5,
    // The number is 1 on Wi-Fi or a cable, and 0 without either. It comes again for another network.
    LocalNetwork = 6,
    // Where the back of the phone points to, up to a hundred times a second. The number has both angles.
    Facing = 7,
    // Headphones that come and go, other apps that want to be heard, and a volume of zero. The text says which.
    Listening = 8,
    // What the person picked. The number is 0 for nothing, 1 for the path of a copy, and 2 for words that say what is wrong.
    Picked = 9,
    // How the installation of a new version goes. The number is Android's status, or one of `Updates.java`, the text
    // Android's own explanation.
    Updates = 10,
    // Whether a file was saved where the person wanted. The number is 0 for no, 1 for yes, and 2 for words that say what is
    // wrong.
    Saved = 11,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub text: String,
    pub number: i64,
}

type Listener = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Default)]
struct Subject {
    listener: Option<Listener>,
    waiting: Vec<Event>,
}

static SUBJECTS: Mutex<Option<HashMap<jint, Subject>>> = Mutex::new(None);

// Replaces the last listener of the topic. What came before there was one comes right away. It's called on Android's
// main thread, or on a thread of the system.
pub fn listen(topic: Topic, listener: impl Fn(Event) + Send + Sync + 'static) {
    let listener: Listener = Arc::new(listener);
    let waiting = {
        let mut subjects = SUBJECTS.lock();
        let subject = subjects.get_or_insert_default().entry(topic as jint).or_default();
        subject.listener = Some(listener.clone());
        std::mem::take(&mut subject.waiting)
    };
    waiting.into_iter().for_each(|event| listener(event));
}

pub fn register() -> Result<()> {
    with_env(|env, app| {
        let class = class(env, app, "Events")?;
        let method = NativeMethod {
            name: "happened".into(),
            sig: "(ILjava/lang/String;J)V".into(),
            fn_ptr: happened as *mut c_void,
        };
        let class: &JClass<'_> = class.as_obj().into();
        env.register_native_methods(class, &[method])
    })
}

extern "system" fn happened(mut env: JNIEnv<'_>, _: JClass<'_>, topic: jint, text: JString<'_>, number: jlong) {
    let text = env.get_string(&text).map(String::from).unwrap_or_default();
    let event = Event { text, number };
    let listener = {
        let mut subjects = SUBJECTS.lock();
        let subject = subjects.get_or_insert_default().entry(topic).or_default();
        if subject.listener.is_none() && subject.waiting.len() < MOST_WAITING {
            subject.waiting.push(event.clone());
        }
        subject.listener.clone()
    };
    if let Some(listener) = listener {
        listener(event);
    }
}
