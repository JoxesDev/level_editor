//! Sample-accurate output engine.
//!
//! One device callback mixes every stem from a single song position, and the
//! editor reads its playhead back from the frames that reached the device. The
//! picture therefore cannot drift from the sound, whatever a seek, a loop or a
//! busy UI thread costs.
use crate::decoder::StemPcm;
use editor_platform::time::{Duration, Instant};
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::AudioEngine;
#[cfg(target_arch = "wasm32")]
pub(crate) use crate::web_engine::AudioEngine;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetronomeClick {
    pub seconds: f64,
    pub accent: bool,
}

#[derive(Clone)]
pub(crate) struct StemMix {
    pub pcm: Arc<StemPcm>,
    pub gain: f32,
}

#[derive(Clone)]
pub(crate) struct Mix {
    pub stems: Vec<StemMix>,
    pub clicks: Arc<Vec<MetronomeClick>>,
    pub click_gain: f32,
    pub speed: f64,
    pub loop_range: Option<(f64, f64)>,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            stems: Vec::new(),
            clicks: Arc::default(),
            click_gain: 0.0,
            speed: 1.0,
            loop_range: None,
        }
    }
}

impl Mix {
    pub fn same_as(&self, other: &Self) -> bool {
        self.stems.len() == other.stems.len()
            && self
                .stems
                .iter()
                .zip(&other.stems)
                .all(|(a, b)| a.gain == b.gain && Arc::ptr_eq(&a.pcm, &b.pcm))
            && Arc::ptr_eq(&self.clicks, &other.clicks)
            && self.click_gain == other.click_gain
            && self.speed == other.speed
            && self.loop_range == other.loop_range
    }
}

/// Where the most recent buffer sits in the song, and when it becomes audible.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub epoch: u64,
    pub anchor: f64,
    pub start: f64,
    pub audible_at: Instant,
    pub buffer_seconds: f64,
    pub speed: f64,
    pub loop_range: Option<(f64, f64)>,
    pub wrapped: bool,
}

impl Clock {
    pub fn delayed(mut self, latency: Duration) -> Self {
        self.audible_at += latency;
        self
    }

    pub fn heard_at(&self, now: Instant) -> f64 {
        // Negative while earlier buffers are still queued in the device.
        let elapsed = if now >= self.audible_at {
            now.duration_since(self.audible_at).as_secs_f64()
        } else {
            -self.audible_at.duration_since(now).as_secs_f64()
        };
        // Never run past the audio that was actually handed to the device.
        let mut position = self.start + elapsed.min(self.buffer_seconds) * self.speed;
        match self.loop_range {
            Some((start, end)) if self.wrapped && position < start => {
                position = (position + end - start).max(start);
            }
            Some((start, end)) if position >= end => {
                position = start + (position - end) % (end - start);
            }
            _ if !self.wrapped => position = position.max(self.anchor),
            _ => {}
        }
        position
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard,
    };

    const CLICK_SECONDS: f64 = 0.04;

    #[derive(Clone, Copy)]
    struct Transport {
        playing: bool,
        position: f64,
        epoch: u64,
    }

    #[derive(Default)]
    struct Shared {
        mix: Option<Mix>,
        /// Handed back so large buffers are never freed on the audio thread.
        retired: Option<Mix>,
        transport: Option<Transport>,
        clock: Option<Clock>,
    }

    fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    struct Renderer {
        shared: Arc<Mutex<Shared>>,
        sample_rate: f64,
        mix: Mix,
        transport: Transport,
        position: f64,
        wrapped: bool,
        next_click: usize,
        /// (seconds since the click started, accent)
        click: Option<(f64, bool)>,
    }

    impl Renderer {
        fn new(shared: Arc<Mutex<Shared>>, sample_rate: u32) -> Self {
            Self {
                shared,
                sample_rate: f64::from(sample_rate),
                mix: Mix::default(),
                transport: Transport {
                    playing: false,
                    position: 0.0,
                    epoch: 0,
                },
                position: 0.0,
                wrapped: false,
                next_click: 0,
                click: None,
            }
        }

        fn find_next_click(&mut self) {
            let position = self.position;
            self.next_click = self
                .mix
                .clicks
                .partition_point(|click| click.seconds < position);
        }

        fn receive(&mut self) {
            let shared = Arc::clone(&self.shared);
            // The UI only holds this lock to move pointers. If it is taken, keep
            // rendering the current state and pick the change up next time.
            let Ok(mut shared) = shared.try_lock() else {
                return;
            };
            if shared.retired.is_none() {
                if let Some(mix) = shared.mix.take() {
                    let clicks_changed = !Arc::ptr_eq(&mix.clicks, &self.mix.clicks);
                    shared.retired = Some(std::mem::replace(&mut self.mix, mix));
                    if clicks_changed {
                        self.find_next_click();
                    }
                }
            }
            if let Some(transport) = shared.transport.take() {
                self.transport = transport;
                self.position = transport.position;
                self.wrapped = false;
                self.click = None;
                self.find_next_click();
            }
        }

        /// `latency` is the audio already queued ahead of this buffer.
        fn render(&mut self, output: &mut [f32], channels: usize, latency: Duration, now: Instant) {
            output.fill(0.0);
            self.receive();
            if !self.transport.playing || channels == 0 {
                return;
            }
            let step = self.mix.speed / self.sample_rate;
            self.wrap(step);
            let start = self.position;
            for frame in output.chunks_exact_mut(channels) {
                self.wrap(step);
                let (mut left, mut right) = (0.0, 0.0);
                for stem in &self.mix.stems {
                    if stem.gain > 0.0 {
                        let (l, r) = stem.pcm.sample_at(self.position);
                        left += l * stem.gain;
                        right += r * stem.gain;
                    }
                }
                let click = self.next_click_sample();
                left = (left + click).clamp(-1.0, 1.0);
                right = (right + click).clamp(-1.0, 1.0);
                if channels == 1 {
                    frame[0] = (left + right) * 0.5;
                } else {
                    frame[0] = left;
                    frame[1] = right;
                }
                self.position += step;
            }
            let clock = Clock {
                epoch: self.transport.epoch,
                anchor: self.transport.position,
                start,
                audible_at: now + latency,
                buffer_seconds: (output.len() / channels) as f64 / self.sample_rate,
                speed: self.mix.speed,
                loop_range: self.mix.loop_range,
                wrapped: self.wrapped,
            };
            if let Ok(mut shared) = self.shared.try_lock() {
                shared.clock = Some(clock);
            }
        }

        fn wrap(&mut self, step: f64) {
            let Some((start, end)) = self.mix.loop_range else {
                return;
            };
            if self.position >= end {
                let overshoot = self.position - end;
                // Keep the sub-sample remainder so repeated loops do not drift.
                self.position = start + if overshoot < step { overshoot } else { 0.0 };
                self.wrapped = true;
                self.find_next_click();
            }
        }

        fn next_click_sample(&mut self) -> f32 {
            while let Some(click) = self.mix.clicks.get(self.next_click) {
                if click.seconds > self.position {
                    break;
                }
                self.click = Some((0.0, click.accent));
                self.next_click += 1;
            }
            let Some((age, accent)) = self.click else {
                return 0.0;
            };
            if age >= CLICK_SECONDS {
                self.click = None;
                return 0.0;
            }
            self.click = Some((age + 1.0 / self.sample_rate, accent));
            let frequency = if accent { 1320.0 } else { 880.0 };
            let envelope = 1.0 - age / CLICK_SECONDS;
            ((age * frequency * std::f64::consts::TAU).sin() * envelope) as f32 * self.mix.click_gain
        }
    }

    pub(crate) struct AudioEngine {
        _stream: cpal::Stream,
        shared: Arc<Mutex<Shared>>,
        failed: Arc<AtomicBool>,
        epoch: u64,
    }

    impl AudioEngine {
        /// Opens the default output, or any other output that works.
        pub fn open() -> Result<Self, String> {
            let host = cpal::default_host();
            let default = host
                .default_output_device()
                .ok_or("No hay ningún dispositivo de salida de audio")?;
            Self::open_device(&default).or_else(|error| {
                host.output_devices()
                    .ok()
                    .and_then(|mut devices| devices.find_map(|d| Self::open_device(&d).ok()))
                    .ok_or(error)
            })
        }

        fn open_device(device: &cpal::Device) -> Result<Self, String> {
            let config = device.default_output_config().map_err(|e| e.to_string())?;
            match config.sample_format() {
                SampleFormat::F32 => Self::open_as::<f32>(device, &config.into()),
                SampleFormat::I16 => Self::open_as::<i16>(device, &config.into()),
                SampleFormat::I32 => Self::open_as::<i32>(device, &config.into()),
                SampleFormat::U16 => Self::open_as::<u16>(device, &config.into()),
                format => Err(format!("Formato de salida de audio no admitido: {format}")),
            }
        }

        fn open_as<T>(device: &cpal::Device, config: &cpal::StreamConfig) -> Result<Self, String>
        where
            T: SizedSample + FromSample<f32>,
        {
            let shared = Arc::new(Mutex::new(Shared::default()));
            let failed = Arc::new(AtomicBool::new(false));
            let channels = usize::from(config.channels);
            let sample_rate = config.sample_rate.0;
            let mut renderer = Renderer::new(Arc::clone(&shared), sample_rate);
            let mut mixed: Vec<f32> = Vec::new();
            let mut device_frames = 0usize;
            let on_error = Arc::clone(&failed);
            let stream = device
                .build_output_stream(
                    config,
                    move |output: &mut [T], info: &cpal::OutputCallbackInfo| {
                        let now = Instant::now();
                        let frames = output.len() / channels.max(1);
                        device_frames = device_frames.max(frames);
                        let latency = if cfg!(windows) {
                            // WASAPI asks for the free part of its buffer; the rest
                            // is still queued. cpal's own estimate reports the free
                            // part instead, which is not the delay.
                            Duration::from_secs_f64(
                                (device_frames - frames) as f64 / f64::from(sample_rate),
                            )
                        } else {
                            let time = info.timestamp();
                            time.playback
                                .duration_since(&time.callback)
                                .unwrap_or_default()
                        };
                        mixed.resize(output.len(), 0.0);
                        renderer.render(&mut mixed, channels, latency, now);
                        for (target, sample) in output.iter_mut().zip(&mixed) {
                            *target = T::from_sample(*sample);
                        }
                    },
                    move |error| {
                        log::warn!("Salida de audio interrumpida: {error}");
                        on_error.store(true, Ordering::Relaxed);
                    },
                    None,
                )
                .map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            Ok(Self {
                _stream: stream,
                shared,
                failed,
                epoch: 0,
            })
        }

        pub fn failed(&self) -> bool {
            self.failed.load(Ordering::Relaxed)
        }

        pub fn set_mix(&self, mix: Mix) {
            let old = {
                let mut shared = lock(&self.shared);
                (shared.mix.replace(mix), shared.retired.take())
            };
            drop(old);
        }

        pub fn start(&mut self, position: f64) {
            self.transport(true, position);
        }

        pub fn stop(&mut self) {
            self.transport(false, 0.0);
        }

        fn transport(&mut self, playing: bool, position: f64) {
            self.epoch += 1;
            lock(&self.shared).transport = Some(Transport {
                playing,
                position,
                epoch: self.epoch,
            });
        }

        /// Song position being heard now; `None` until the last start is rendered.
        /// `extra_latency` is what the device adds without reporting it.
        pub fn position(&self, now: Instant, extra_latency: Duration) -> Option<f64> {
            let (clock, retired) = {
                let mut shared = lock(&self.shared);
                (shared.clock, shared.retired.take())
            };
            drop(retired);
            clock
                .filter(|clock| clock.epoch == self.epoch)
                .map(|clock| clock.delayed(extra_latency).heard_at(now))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::decoder::StemPcm;

        const DEVICE_RATE: u32 = 48_000;

        fn pulses(sample_rate: u32, seconds: f64, at: &[f64]) -> Arc<StemPcm> {
            let mut samples = vec![0i16; (seconds * f64::from(sample_rate)) as usize];
            for time in at {
                samples[(time * f64::from(sample_rate)).round() as usize] = i16::MAX;
            }
            Arc::new(StemPcm {
                sample_rate,
                channels: 1,
                samples,
            })
        }

        fn renderer(mix: Mix, position: f64) -> Renderer {
            let shared = Arc::new(Mutex::new(Shared {
                mix: Some(mix),
                transport: Some(Transport {
                    playing: true,
                    position,
                    epoch: 1,
                }),
                ..Default::default()
            }));
            Renderer::new(shared, DEVICE_RATE)
        }

        fn mix(stems: &[Arc<StemPcm>]) -> Mix {
            Mix {
                stems: stems
                    .iter()
                    .map(|pcm| StemMix {
                        pcm: Arc::clone(pcm),
                        gain: 0.5,
                    })
                    .collect(),
                ..Default::default()
            }
        }

        fn render(renderer: &mut Renderer, seconds: f64) -> Vec<f32> {
            let mut left = Vec::new();
            while (left.len() as f64) < seconds * f64::from(DEVICE_RATE) {
                let mut block = [0.0; 960];
                renderer.render(&mut block, 2, Duration::ZERO, Instant::now());
                left.extend(block.chunks_exact(2).map(|frame| frame[0]));
            }
            left
        }

        fn peak_seconds(samples: &[f32]) -> f64 {
            let (index, _) = samples
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap();
            index as f64 / f64::from(DEVICE_RATE)
        }

        #[test]
        fn a_late_seek_lands_on_the_exact_sample_for_every_stem_rate() {
            for rate in [44_100, 48_000, 22_050] {
                let mut renderer = renderer(mix(&[pulses(rate, 202.0, &[200.5])]), 200.0);
                let heard = 200.0 + peak_seconds(&render(&mut renderer, 1.0));
                assert!((heard - 200.5).abs() < 0.0001, "{rate} Hz: {heard}");
            }
        }

        #[test]
        fn stems_with_different_sample_rates_stay_aligned_and_follow_speed() {
            let stems = [
                pulses(44_100, 202.0, &[200.5]),
                pulses(48_000, 202.0, &[200.5]),
            ];
            let mut together = mix(&stems);
            together.speed = 0.5;
            let output = render(&mut renderer(together, 200.0), 2.0);
            // Both pulses add up only if they land on the same output frame.
            assert!(output.iter().cloned().fold(0.0, f32::max) > 0.8);
            assert!((peak_seconds(&output) - 1.0).abs() < 0.0001);
        }

        #[test]
        fn loops_repeat_on_the_exact_sample_without_drift() {
            let mut looped = mix(&[pulses(48_000, 4.0, &[1.25])]);
            looped.loop_range = Some((1.0, 1.5));
            let output = render(&mut renderer(looped, 1.0), 5.0);
            let hits: Vec<_> = output
                .iter()
                .enumerate()
                .filter(|(_, sample)| **sample > 0.4)
                .map(|(index, _)| index as i64)
                .collect();
            assert_eq!(hits.len(), 10);
            for (lap, hit) in hits.iter().enumerate() {
                assert!((hit - (12_000 + 24_000 * lap as i64)).abs() <= 1);
            }
        }

        #[test]
        fn metronome_clicks_start_on_their_beat_and_not_when_resuming_between_beats() {
            let clicks = [0.5, 1.0, 1.5]
                .map(|seconds| MetronomeClick {
                    seconds,
                    accent: seconds == 1.0,
                })
                .to_vec();
            let metronome = Mix {
                clicks: Arc::new(clicks),
                click_gain: 1.0,
                ..Default::default()
            };
            let output = render(&mut renderer(metronome, 0.75), 0.5);
            let first = output.iter().position(|sample| *sample != 0.0).unwrap();
            assert!((first as i64 - 12_000).abs() <= 2, "{first}");
        }

        #[test]
        fn the_playhead_follows_audible_frames_instead_of_wall_time() {
            let now = Instant::now();
            let clock = Clock {
                epoch: 1,
                anchor: 10.0,
                start: 10.0,
                audible_at: now + Duration::from_millis(20),
                buffer_seconds: 0.01,
                speed: 0.5,
                loop_range: None,
                wrapped: false,
            };
            // Holds the target until the first frame can be heard.
            assert_eq!(clock.heard_at(now), 10.0);
            let at = |ms| clock.heard_at(now + Duration::from_millis(ms));
            assert!((at(26) - 10.003).abs() < 1e-6);
            // An underrun stops the picture together with the sound.
            assert!((at(5_000) - 10.005).abs() < 1e-6);
        }

        #[test]
        fn unreported_device_latency_delays_the_playhead_by_the_same_amount() {
            let now = Instant::now();
            let clock = Clock {
                epoch: 1,
                anchor: 10.0,
                start: 12.0,
                audible_at: now,
                buffer_seconds: 0.01,
                speed: 1.0,
                loop_range: None,
                wrapped: false,
            };
            let delayed = clock.delayed(Duration::from_millis(200));
            assert!((delayed.heard_at(now) - 11.8).abs() < 1e-6);
            // Right after a seek it waits at the target instead of showing the past.
            let started = Clock {
                anchor: 12.0,
                ..delayed
            };
            assert_eq!(started.heard_at(now), 12.0);
        }

        #[test]
        fn the_playhead_reports_the_loop_tail_until_the_wrap_is_audible() {
            let now = Instant::now();
            let clock = Clock {
                epoch: 1,
                anchor: 1.0,
                start: 1.0,
                audible_at: now + Duration::from_millis(20),
                buffer_seconds: 0.01,
                speed: 1.0,
                loop_range: Some((1.0, 3.0)),
                wrapped: true,
            };
            assert!((clock.heard_at(now) - 2.98).abs() < 1e-6);
            let later = clock.heard_at(now + Duration::from_millis(25));
            assert!((later - 1.005).abs() < 1e-6);
        }
    }
}
