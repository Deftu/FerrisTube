use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures::channel::mpsc::UnboundedSender;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs as Moved,
    SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs as Pressed, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, Ref, factory};

use crate::worker::Order;
use crate::{Media, Picture, Press};

// For the keys that wind forward and back, which say nothing about how far.
const STEP: f64 = 10.0;

pub struct Session {
    window: isize,
}

struct Shown {
    controls: SystemMediaTransportControls,
    pressed: i64,
    moved: i64,
}

// Has to outlive everything that was made with it.
struct Com;

impl Com {
    fn start() -> Result<Self> {
        // SAFETY: it has no conditions, and a success is matched by the call in `drop`, on the same thread, as this
        // never leaves `Session::run`.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }.context("COM didn't start")?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: see `start`.
        unsafe { CoUninitialize() };
    }
}

impl Session {
    pub fn new(window: Option<&dyn HasWindowHandle>, _: PathBuf) -> Result<Self> {
        let handle = window.and_then(|window| window.window_handle().ok()).map(|handle| handle.as_raw());
        let Some(RawWindowHandle::Win32(handle)) = handle else {
            bail!("the window has no handle");
        };
        Ok(Self { window: handle.hwnd.get() })
    }

    pub fn run(self, orders: &Receiver<Order>, presses: &UnboundedSender<Press>) -> Result<()> {
        let _com = Com::start()?;
        let mut shown: Option<Shown> = None;
        for order in orders {
            let result = match (order, &shown) {
                (Order::Clear, _) => {
                    shown = None;
                    Ok(())
                }
                (Order::Show(media), Some(shown)) => shown.show(&media),
                (Order::Show(media), None) => {
                    shown.insert(Shown::new(HWND(self.window as *mut _), presses)?).show(&media)
                }
                (Order::ShowPicture(picture), Some(shown)) => shown.show_picture(picture.as_ref()),
                (Order::ShowPicture(_), None) => Ok(()),
            };
            if let Err(error) = result {
                log::warn!("the media controls stayed as they were: {error:#}");
            }
        }
        Ok(())
    }
}

impl Shown {
    fn new(window: HWND, presses: &UnboundedSender<Press>) -> Result<Self> {
        let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: Windows checks the handle, and it fails without harm if the window is gone by now.
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(window) }.context("the window has no media controls")?;
        let sender = presses.clone();
        let pressed = controls.ButtonPressed(&TypedEventHandler::new(move |_, event: Ref<'_, Pressed>| {
            if let Some(press) = press(event.ok()?.Button()?) {
                let _ = sender.unbounded_send(press);
            }
            Ok(())
        }))?;
        let sender = presses.clone();
        let moved =
            controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(move |_, event: Ref<'_, Moved>| {
                let position = Duration::from(event.ok()?.RequestedPlaybackPosition()?);
                let _ = sender.unbounded_send(Press::SeekTo(position.as_secs_f64()));
                Ok(())
            }))?;
        Ok(Self { controls, pressed, moved })
    }

    fn show(&self, media: &Media) -> Result<()> {
        let controls = &self.controls;
        let Media { buttons, .. } = media;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsNextEnabled(buttons.has_next)?;
        controls.SetIsPreviousEnabled(buttons.has_previous)?;
        controls.SetIsFastForwardEnabled(buttons.can_seek)?;
        controls.SetIsRewindEnabled(buttons.can_seek)?;
        controls.SetPlaybackRate(media.speed)?;
        let display = controls.DisplayUpdater()?;
        // The one with a line for who it's from. Browsers use it for videos too.
        display.SetType(MediaPlaybackType::Music)?;
        let words = display.MusicProperties()?;
        words.SetTitle(&HSTRING::from(&media.title))?;
        words.SetArtist(&HSTRING::from(media.channel.as_deref().unwrap_or_default()))?;
        display.Update()?;
        self.show_position(media)?;
        let status = if media.is_playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused };
        controls.SetPlaybackStatus(status)?;
        // Last, so that nothing half done shows at the start.
        controls.SetIsEnabled(true)?;
        Ok(())
    }

    // An empty timeline hides it.
    fn show_position(&self, media: &Media) -> Result<()> {
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        if let Some(length) = media.length {
            let (start, end) = (TimeSpan::default(), TimeSpan::from(length));
            let position = TimeSpan::from(media.position.min(length));
            let (earliest, latest) = if media.buttons.can_seek { (start, end) } else { (position, position) };
            timeline.SetStartTime(start)?;
            timeline.SetEndTime(end)?;
            timeline.SetMinSeekTime(earliest)?;
            timeline.SetMaxSeekTime(latest)?;
            timeline.SetPosition(position)?;
        }
        self.controls.UpdateTimelineProperties(&timeline)?;
        Ok(())
    }

    fn show_picture(&self, picture: Option<&Picture>) -> Result<()> {
        let display = self.controls.DisplayUpdater()?;
        match picture {
            Some(picture) => display.SetThumbnail(&stream(picture.file())?)?,
            None => display.SetThumbnail(None)?,
        }
        display.Update()?;
        Ok(())
    }

    fn let_go(&self) -> Result<()> {
        let controls = &self.controls;
        controls.RemoveButtonPressed(self.pressed)?;
        controls.RemovePlaybackPositionChangeRequested(self.moved)?;
        controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        let display = controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.Update()?;
        controls.SetIsEnabled(false)?;
        Ok(())
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        // Windows removes all of it itself if the window is gone already.
        if let Err(error) = self.let_go() {
            log::debug!("the media controls were gone: {error:#}");
        }
    }
}

fn stream(file: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(file)?;
    writer.StoreAsync()?.join()?;
    // The writer would close it.
    writer.DetachStream()?;
    stream.Seek(0)?;
    Ok(RandomAccessStreamReference::CreateFromStream(&stream)?)
}

fn press(button: Button) -> Option<Press> {
    Some(match button {
        Button::Play => Press::Play,
        Button::Pause => Press::Pause,
        Button::Stop => Press::Stop,
        Button::Next => Press::Next,
        Button::Previous => Press::Previous,
        Button::FastForward => Press::SeekBy(STEP),
        Button::Rewind => Press::SeekBy(-STEP),
        _ => return None,
    })
}
