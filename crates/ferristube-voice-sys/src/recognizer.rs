use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::thread::available_parallelism;

use anyhow::{Context, Result};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState, get_lang_str,
    install_logging_hooks,
};

use super::RATE;
use super::listener::Shared;
use crate::Language;

// The model looks at 30 seconds at a time, in this many steps. Most of that is empty, and takes as long.
const ALL_STEPS: i32 = 1500;
const FEWEST_STEPS: i32 = 512;
// With too few, it can repeat itself or miss the end.
const FEWEST_LAST_STEPS: i32 = 768;
const STEPS_IN_SECOND: usize = 50;
const SPARE_STEPS: i32 = 100;
// It refuses anything shorter than a second.
const SHORTEST: usize = RATE + RATE / 5;
const MAX_THREADS: usize = 4;
const BEAMS: i32 = 5;
// The model is this sure that nobody spoke.
const SILENCE: f32 = 0.8;

// The recognizer is built for processors with these.
#[cfg(target_arch = "x86_64")]
pub fn is_supported() -> bool {
    is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi2")
}

#[cfg(not(target_arch = "x86_64"))]
pub fn is_supported() -> bool {
    true
}

pub struct Recognizer {
    state: WhisperState,
    // Nothing while it still has to be found out.
    language: Option<&'static str>,
    threads: i32,
}

// What a recognition checks to see whether it is still wanted.
struct Wanted<'a> {
    shared: &'a Shared,
    is_last: bool,
}

impl Recognizer {
    pub fn load(model: &Path, language: Option<&'static Language>) -> Result<Self> {
        install_logging_hooks();
        let context = WhisperContext::new_with_params(model, WhisperContextParameters::default());
        let state = context.context("loading the voice model")?.create_state().context("starting the voice model")?;
        // Half of them, because most processors count each core twice.
        let threads = available_parallelism().map_or(1, |count| count.get() / 2).clamp(1, MAX_THREADS) as i32;
        Ok(Self { state, language: language.map(|language| language.code), threads })
    }

    // Nothing if it isn't wanted any more.
    pub fn words(&mut self, mut sound: Vec<f32>, is_last: bool, shared: &Shared) -> Result<Option<String>> {
        let steps = (sound.len() * STEPS_IN_SECOND / RATE) as i32 + SPARE_STEPS;
        sound.resize(sound.len().max(SHORTEST), 0.0);
        let wanted = Wanted { shared, is_last };
        let strategy = if is_last {
            SamplingStrategy::BeamSearch { beam_size: BEAMS, patience: -1.0 }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut params = FullParams::new(strategy);
        params.set_n_threads(self.threads);
        params.set_language(Some(self.language.unwrap_or("auto")));
        params.set_no_context(true);
        params.set_no_timestamps(true);
        params.set_single_segment(true);
        params.set_suppress_nst(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        let fewest = if is_last { FEWEST_LAST_STEPS } else { FEWEST_STEPS };
        params.set_audio_ctx(steps.clamp(fewest, ALL_STEPS));
        if !is_last {
            // It would start over with other settings when it isn't sure.
            params.set_temperature_inc(0.0);
        }
        // SAFETY: `wanted` outlives `full`, which is the only one to call this and is done with it when it returns.
        unsafe {
            params.set_abort_callback(Some(is_unwanted));
            params.set_abort_callback_user_data((&raw const wanted).cast_mut().cast());
        }
        let result = self.state.full(params, &sound);
        if wanted.is_over() {
            return Ok(None);
        }
        result.context("recognizing the words")?;
        if self.language.is_none() {
            self.language = get_lang_str(self.state.full_lang_id_from_state());
        }
        let mut words = String::new();
        for part in self.state.as_iter().filter(|part| part.no_speech_probability() < SILENCE) {
            words.push_str(&part.to_str_lossy().context("reading the words")?);
        }
        Ok(Some(tidy(&words)))
    }
}

impl Wanted<'_> {
    fn is_over(&self) -> bool {
        self.shared.is_closed.load(Ordering::Relaxed)
            || (!self.is_last && self.shared.is_finished.load(Ordering::Relaxed))
    }
}

unsafe extern "C" fn is_unwanted(wanted: *mut c_void) -> bool {
    // SAFETY: it's the `Wanted` that `words` gave along, which only has shared parts.
    unsafe { &*wanted.cast::<Wanted>() }.is_over()
}

// A search has no full stop, and sounds like "[Music]" aren't words.
fn tidy(words: &str) -> String {
    let (mut tidy, mut depth) = (String::with_capacity(words.len()), 0_usize);
    for letter in words.chars() {
        match letter {
            '[' | '(' | '（' | '【' => depth += 1,
            ']' | ')' | '）' | '】' => depth = depth.saturating_sub(1),
            '♪' | '♫' | '*' => {}
            letter if depth == 0 => tidy.push(letter),
            _ => {}
        }
    }
    let is_edge = |letter: char| letter.is_whitespace() || ".,!?;:…。、，！？؟।\"“”„«»-–—".contains(letter);
    let words = tidy.trim_start_matches(|letter: char| is_edge(letter) && letter != '.').trim_end_matches(is_edge);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}
