use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Error, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::{Problem, RATE};

// Where a person can let programs use the microphone. On Linux, no desktop has such a page for all programs.
#[cfg(target_os = "macos")]
pub const PERMISSION_PAGE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
#[cfg(not(target_os = "macos"))]
pub const PERMISSION_PAGE: &str = "";

// Longer than anyone waits between two reads.
const BUFFER: Duration = Duration::from_secs(1);

// Listens for as long as it exists.
pub struct Microphone {
    // Stops when it's dropped.
    _stream: Stream,
    samples: Consumer<f32>,
    rate: Rate,
    is_lost: Arc<AtomicBool>,
}

// Turns the device's rate into the model's: each new sample is the average of the old ones that it stands for.
struct Rate {
    // New samples for each old one.
    step: f64,
    progress: f64,
    sum: f32,
    count: u32,
    last: f32,
}

impl Microphone {
    pub fn open() -> Result<Self, Problem> {
        #[cfg(target_os = "android")]
        crate::microphone::android::ask()?;
        let device = cpal::default_host().default_input_device().ok_or(Problem::NoMicrophone)?;
        let supported = device.default_input_config().map_err(problem)?;
        let config = supported.config();
        let capacity = (f64::from(config.sample_rate) * BUFFER.as_secs_f64()) as usize;
        let (sound, samples) = RingBuffer::new(capacity);
        let is_lost = Arc::new(AtomicBool::new(false));
        let rate = Rate::from(config.sample_rate);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => start::<f32>(&device, config, sound, &is_lost),
            SampleFormat::I32 => start::<i32>(&device, config, sound, &is_lost),
            SampleFormat::I16 => start::<i16>(&device, config, sound, &is_lost),
            SampleFormat::U8 => start::<u8>(&device, config, sound, &is_lost),
            format => return Err(Problem::Other(anyhow!("the microphone uses an unsupported format ({format})"))),
        }?;
        stream.play().map_err(problem)?;
        Ok(Self { _stream: stream, samples, rate, is_lost })
    }

    // Adds what was heard since the last time.
    pub fn read(&mut self, sound: &mut Vec<f32>) -> Result<(), Problem> {
        if self.is_lost.load(Ordering::Relaxed) {
            return Err(Problem::NoMicrophone);
        }
        while let Ok(sample) = self.samples.pop() {
            self.rate.add(sample, sound);
        }
        Ok(())
    }
}

fn start<T: SizedSample>(
    device: &Device,
    config: StreamConfig,
    mut sound: Producer<f32>,
    is_lost: &Arc<AtomicBool>,
) -> Result<Stream, Problem>
where
    f32: FromSample<T>,
{
    let (channels, is_lost) = (usize::from(config.channels.max(1)), is_lost.clone());
    let hear = move |heard: &[T], _: &_| {
        for frame in heard.chunks_exact(channels) {
            let sum: f32 = frame.iter().map(|sample| f32::from_sample(*sample)).sum();
            // Nobody reads any more if there is no room.
            let _ = sound.push(sum / channels as f32);
        }
    };
    let fail = move |error: cpal::Error| {
        if !matches!(error.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged) {
            log::warn!("the microphone: {error}");
            is_lost.store(true, Ordering::Relaxed);
        }
    };
    device.build_input_stream(config, hear, fail, None).map_err(problem)
}

impl Rate {
    fn from(rate: u32) -> Self {
        Self { step: RATE as f64 / f64::from(rate.max(1)), progress: 0.0, sum: 0.0, count: 0, last: 0.0 }
    }

    fn add(&mut self, sample: f32, sound: &mut Vec<f32>) {
        self.sum += sample;
        self.count += 1;
        self.progress += self.step;
        while self.progress >= 1.0 {
            self.progress -= 1.0;
            if self.count > 0 {
                self.last = self.sum / self.count as f32;
                (self.sum, self.count) = (0.0, 0);
            }
            sound.push(self.last);
        }
    }
}

fn problem(error: cpal::Error) -> Problem {
    match error.kind() {
        ErrorKind::PermissionDenied => Problem::NoPermission,
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => Problem::NoMicrophone,
        _ => Problem::Other(Error::new(error).context("listening to the microphone")),
    }
}
