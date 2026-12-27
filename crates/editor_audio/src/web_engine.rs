//! Browser output. `web/audio-worklet.js` mixes on the audio thread with the
//! same rules as the native renderer; this side sends changes and reads back
//! the position of the block being heard.
use crate::engine::{Clock, Mix};
use editor_platform::time::{Duration, Instant};
use js_sys::{Float64Array, Int16Array, Uint8Array};
use std::{cell::RefCell, sync::Arc};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioOpen)]
    fn audio_open() -> bool;
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioStem)]
    fn audio_stem(id: u32, samples: Int16Array, channels: u32, rate: u32);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioRelease)]
    fn audio_release(id: u32);
    /// `stems` alternates stem id and gain.
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioMix)]
    fn audio_mix(stems: Float64Array, click_gain: f32, speed: f64, loop_start: f64, loop_end: f64);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioClicks)]
    fn audio_clicks(seconds: Float64Array, accents: Uint8Array);
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioTransport)]
    fn audio_transport(playing: bool, position: f64, epoch: f64);
    /// Epoch, anchor, start, seconds until audible, speed, loop start, loop
    /// end and wrapped; undefined until a block has been rendered.
    #[wasm_bindgen(js_namespace = EditorHost, js_name = audioClock)]
    fn audio_clock() -> Option<Float64Array>;
}

/// Reports arrive about every 20 ms. Without news for this long the sound
/// stopped, for example during a phone call, and so does the playhead.
const REPORT_TIMEOUT_SECONDS: f64 = 0.25;

pub(crate) fn release_stem(id: u32) {
    audio_release(id);
}

pub(crate) struct AudioEngine {
    epoch: u64,
    clicks: RefCell<Option<Arc<Vec<crate::engine::MetronomeClick>>>>,
}

impl AudioEngine {
    pub fn open() -> Result<Self, String> {
        if !audio_open() {
            return Err("Este navegador no admite AudioWorklet".into());
        }
        Ok(Self {
            epoch: 0,
            clicks: RefCell::default(),
        })
    }

    pub fn failed(&self) -> bool {
        false
    }

    pub fn set_mix(&self, mix: Mix) {
        let mut stems = Vec::with_capacity(mix.stems.len() * 2);
        for stem in &mix.stems {
            if let Some(samples) = stem.pcm.samples.take() {
                audio_stem(
                    stem.pcm.id,
                    samples,
                    stem.pcm.channels as u32,
                    stem.pcm.sample_rate,
                );
            }
            stems.extend([f64::from(stem.pcm.id), f64::from(stem.gain)]);
        }
        let mut sent = self.clicks.borrow_mut();
        if sent.as_ref().is_none_or(|sent| !Arc::ptr_eq(sent, &mix.clicks)) {
            let seconds: Vec<_> = mix.clicks.iter().map(|click| click.seconds).collect();
            let accents: Vec<_> = mix.clicks.iter().map(|click| click.accent as u8).collect();
            audio_clicks(seconds[..].into(), accents[..].into());
            *sent = Some(Arc::clone(&mix.clicks));
        }
        let (start, end) = mix.loop_range.unwrap_or((0.0, 0.0));
        audio_mix(stems[..].into(), mix.click_gain, mix.speed, start, end);
    }

    pub fn start(&mut self, position: f64) {
        self.epoch += 1;
        audio_transport(true, position, self.epoch as f64);
    }

    pub fn stop(&mut self) {
        self.epoch += 1;
        audio_transport(false, 0.0, self.epoch as f64);
    }

    pub fn position(&self, now: Instant, extra_latency: Duration) -> Option<f64> {
        let values = audio_clock()?.to_vec();
        let [epoch, anchor, start, delay, speed, loop_start, loop_end, wrapped] = values[..] else {
            return None;
        };
        if epoch != self.epoch as f64 {
            return None;
        }
        let offset = Duration::from_secs_f64(delay.abs().min(3600.0));
        let clock = Clock {
            epoch: self.epoch,
            anchor,
            start,
            audible_at: if delay >= 0.0 {
                now + offset
            } else {
                now.checked_sub(offset).unwrap_or(now)
            },
            buffer_seconds: REPORT_TIMEOUT_SECONDS,
            speed,
            loop_range: (loop_end > loop_start).then_some((loop_start, loop_end)),
            wrapped: wrapped != 0.0,
        };
        Some(clock.delayed(extra_latency).heard_at(now))
    }
}
