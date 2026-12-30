use std::path::Path;
use std::sync::mpsc::{Receiver, Sender as Orders, channel};
use std::thread::{JoinHandle, spawn};

use anyhow::{Result, anyhow};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use url::Url;
use windows::Data::Xml::Dom::{XmlDocument, XmlElement};
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::{HSTRING, IInspectable, h};
use windows_registry::CURRENT_USER;

use crate::{Notification, Sender};

// Only for notifications. The process itself has none, because a pinned shortcut without the same one would get a
// second button on the taskbar.
const APP: &str = "Deftu.FerrisTube";
// Windows' own classes for this user, where it looks up the name and the icon.
const APPS: &str = r"Software\Classes\AppUserModelId";
// Windows keeps no more of one app.
const MOST: usize = 20;

// Windows can take a while to answer, so all of it happens on a thread of its own, in order.
pub struct Center {
    orders: Orders<Order>,
    thread: JoinHandle<()>,
}

enum Order {
    Register(Sender),
    Unregister,
    Show(Notification),
    Clear,
}

struct Worker {
    clicks: UnboundedSender<String>,
    // Windows only tells about clicks on those that still exist here.
    shown: Vec<ToastNotification>,
}

impl Center {
    pub const IS_SUPPORTED: bool = true;

    // With the IDs of those that are clicked.
    pub fn start() -> (Self, UnboundedReceiver<String>) {
        let (orders, received) = channel();
        let (clicks, clicked) = unbounded();
        let thread = spawn(move || Worker { clicks, shown: Vec::new() }.run(&received));
        (Self { orders, thread }, clicked)
    }

    fn order(&self, order: Order) {
        if self.orders.send(order).is_err() {
            log::warn!("the thread for notifications has stopped");
        }
    }

    // Goes before the first one that shows. Also removes what a crash has left behind.
    pub fn register(&self, sender: Sender) {
        self.order(Order::Register(sender));
    }

    pub fn unregister(&self) {
        self.order(Order::Unregister);
    }

    pub fn show(&self, notification: Notification) {
        self.order(Order::Show(notification));
    }

    // Removes all of them from Windows' list.
    pub fn clear(&self) {
        self.order(Order::Clear);
    }

    // Blocks until everything is done.
    pub fn close(self) {
        let Self { orders, thread } = self;
        drop(orders);
        if thread.join().is_err() {
            log::warn!("the thread for notifications panicked");
        }
    }
}

impl Worker {
    fn run(mut self, orders: &Receiver<Order>) {
        for order in orders {
            let done = match order {
                Order::Register(sender) => register(&sender).and_then(|()| self.clear()),
                // Windows has to know the app to remove its notifications.
                Order::Unregister => self.clear().and(unregister()),
                Order::Show(notification) => self.show(&notification),
                Order::Clear => self.clear(),
            };
            if let Err(error) = done {
                log::warn!("notifications: {error:#}");
            }
        }
    }

    fn show(&mut self, notification: &Notification) -> Result<()> {
        let toast = ToastNotification::CreateToastNotification(&document(notification)?)?;
        // Nothing would answer a click by then.
        toast.SetExpiresOnReboot(true)?;
        let (clicks, id) = (self.clicks.clone(), notification.id.clone());
        toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
            let _ = clicks.unbounded_send(id.clone());
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?.Show(&toast)?;
        if self.shown.len() == MOST {
            self.shown.remove(0);
        }
        self.shown.push(toast);
        Ok(())
    }

    fn clear(&mut self) -> Result<()> {
        self.shown.clear();
        Ok(ToastNotificationManager::History()?.ClearWithId(&HSTRING::from(APP))?)
    }
}

fn register(sender: &Sender) -> Result<()> {
    let key = CURRENT_USER.create(format!(r"{APPS}\{APP}"))?;
    key.set_string("DisplayName", &sender.name)?;
    key.set_string("IconUri", sender.icon.to_string_lossy())?;
    Ok(())
}

fn unregister() -> Result<()> {
    let path = format!(r"{APPS}\{APP}");
    if CURRENT_USER.open(&path).is_ok() {
        CURRENT_USER.remove_tree(path)?;
    }
    Ok(())
}

fn document(notification: &Notification) -> Result<XmlDocument> {
    let document = XmlDocument::new()?;
    let toast = document.CreateElement(h!("toast"))?;
    document.AppendChild(&toast)?;
    let visual = document.CreateElement(h!("visual"))?;
    toast.AppendChild(&visual)?;
    let binding = document.CreateElement(h!("binding"))?;
    binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
    visual.AppendChild(&binding)?;

    for text in [Some(&notification.title), notification.text.as_ref()].into_iter().flatten() {
        let element = document.CreateElement(h!("text"))?;
        element.SetInnerText(&HSTRING::from(text))?;
        binding.AppendChild(&element)?;
    }
    if let Some(avatar) = &notification.avatar {
        let image = image(&document, avatar)?;
        image.SetAttribute(h!("placement"), h!("appLogoOverride"))?;
        image.SetAttribute(h!("hint-crop"), h!("circle"))?;
        binding.AppendChild(&image)?;
    }
    if let Some(picture) = &notification.picture {
        binding.AppendChild(&image(&document, picture)?)?;
    }
    if notification.is_silent {
        let audio = document.CreateElement(h!("audio"))?;
        audio.SetAttribute(h!("silent"), h!("true"))?;
        toast.AppendChild(&audio)?;
    }
    Ok(document)
}

fn image(document: &XmlDocument, file: &Path) -> Result<XmlElement> {
    let address = Url::from_file_path(file).map_err(|()| anyhow!("a picture without a full path"))?;
    let image = document.CreateElement(h!("image"))?;
    image.SetAttribute(h!("src"), &HSTRING::from(address.as_str()))?;
    Ok(image)
}
