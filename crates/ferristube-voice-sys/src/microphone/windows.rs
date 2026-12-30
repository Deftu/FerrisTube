use std::slice::from_raw_parts;

use anyhow::Error;
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_NOT_FOUND};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eConsole,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::Error as WindowsError;

use crate::{Problem, RATE};

// Where a person can let programs use the microphone.
pub const PERMISSION_PAGE: &str = "ms-settings:privacy-microphone";

const SAMPLE: u16 = size_of::<f32>() as u16;
// In units of 100 nanoseconds. Longer than anyone waits between two reads.
const BUFFER: i64 = 10_000_000;

// Listens for as long as it exists. Windows converts the sound to one channel with the model's rate.
pub struct Microphone {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    // Last, so that the two above are gone before COM is.
    _com: Com,
}

struct Com;

impl Microphone {
    pub fn open() -> Result<Self, Problem> {
        Self::start().map_err(problem)
    }

    fn start() -> Result<Self, WindowsError> {
        let com = Com::start()?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * u32::from(SAMPLE),
            nBlockAlign: SAMPLE,
            wBitsPerSample: 8 * SAMPLE,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: COM runs on this thread for as long as `com` exists, and `format` outlives the call it's for.
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &raw const format, None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture, _com: com })
        }
    }

    // Adds what was heard since the last time.
    pub fn read(&mut self, sound: &mut Vec<f32>) -> Result<(), Problem> {
        self.take(sound).map_err(problem)
    }

    fn take(&mut self, sound: &mut Vec<f32>) -> Result<(), WindowsError> {
        // SAFETY: Windows fills in `data` with `count` samples of the format above. They are copied before they are
        // given back, and given back before the next ones are asked for.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                let length = count as usize;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    sound.resize(sound.len() + length, 0.0);
                } else {
                    sound.extend_from_slice(from_raw_parts(data.cast::<f32>(), length));
                }
                self.capture.ReleaseBuffer(count)?;
            }
        }
        Ok(())
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        // SAFETY: it was started, and COM still runs.
        if let Err(error) = unsafe { self.client.Stop() } {
            log::warn!("the microphone didn't stop: {error}");
        }
    }
}

impl Com {
    fn start() -> Result<Self, WindowsError> {
        // SAFETY: paired with the call in `drop`, on the same thread because a `Microphone` can't leave it.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `start` succeeded, and every object made since is gone.
        unsafe { CoUninitialize() };
    }
}

fn problem(error: WindowsError) -> Problem {
    match error.code() {
        E_ACCESSDENIED => Problem::NoPermission,
        AUDCLNT_E_DEVICE_INVALIDATED => Problem::NoMicrophone,
        code if code == ERROR_NOT_FOUND.to_hresult() => Problem::NoMicrophone,
        _ => Problem::Other(Error::new(error).context("listening to the microphone")),
    }
}
