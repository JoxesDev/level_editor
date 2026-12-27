use crate::{
    decoder::{probe_audio_duration, StemPcm, WaveformData},
    decoding::Decoding,
    engine::{AudioEngine, Mix, StemMix},
};
use editor_platform::time::{Duration, Instant};
use log::warn;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub use crate::engine::MetronomeClick;

pub const MAX_OUTPUT_LATENCY_MS: f32 = 500.0;
/// A device that never asks for audio must not freeze the transport.
const DEVICE_START_TIMEOUT: Duration = Duration::from_secs(2);

pub const STEM_DEFINITIONS: &[(&str, &str)] = &[
    ("song", "Canción completa"),
    ("rhythm", "Guitarra rítmica"),
    ("guitar", "Guitarra"),
    ("bass", "Bajo"),
    ("drums", "Batería"),
    ("keys", "Teclado"),
    ("vocals", "Voces"),
    ("crowd", "Público / ambiente"),
];

pub struct AudioStem {
    pub id: String,
    pub name: String,
    pub path: Option<PathBuf>,
    pub duration_seconds: f32,
    pub volume: f32,
    pub muted: bool,
    pub solo: bool,
    pcm: Option<Arc<StemPcm>>,
    decoding: Option<Decoding>,
    /// Only filled in the browser, where one decode serves both uses.
    pub waveform: Option<Arc<WaveformData>>,
}

impl AudioStem {
    fn unload(&mut self) {
        self.path = None;
        self.duration_seconds = 0.0;
        self.muted = false;
        self.solo = false;
        self.volume = 1.0;
        self.pcm = None;
        self.decoding = None;
        self.waveform = None;
    }
}

pub fn stem_id_from_path(path: &Path) -> &'static str {
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    for (id, _) in STEM_DEFINITIONS.iter().skip(1) {
        if name.contains(id) {
            return id;
        }
    }
    if name.contains("piano") || name.contains("keyboard") {
        "keys"
    } else {
        "song"
    }
}

pub fn stem_gain(volume: f32, master: f32, muted: bool, solo: bool, any_solo: bool) -> f32 {
    if muted || (any_solo && !solo) {
        0.0
    } else {
        volume.clamp(0.0, 1.0) * master.clamp(0.0, 1.0)
    }
}

pub struct AudioPlayer {
    engine: Option<AudioEngine>,
    /// When the engine was last started; `None` while it is not the clock.
    engine_started: Option<Instant>,
    /// Play was requested before every stem finished decoding.
    waiting_for_stems: bool,
    sent_mix: Mix,
    clicks: Arc<Vec<MetronomeClick>>,
    pub stems: Vec<AudioStem>,
    pub duration_seconds: f32,
    pub is_playing: bool,
    pub playhead_seconds: f32,
    last_update: Instant,
    pub volume: f32,
    pub playback_speed: f32,
    pub loop_range: Option<(f32, f32)>,
    pub metronome_enabled: bool,
    pub metronome_volume: f32,
    /// Delay of the output device that the system does not report, such as
    /// the one wireless headphones add.
    pub output_latency_ms: f32,
    pub last_error: Option<String>,
}

fn open_engine() -> Option<AudioEngine> {
    AudioEngine::open()
        .map_err(|error| warn!("Audio no disponible: {error}"))
        .ok()
}

impl AudioPlayer {
    pub fn new() -> Self {
        Self {
            engine: open_engine(),
            engine_started: None,
            waiting_for_stems: false,
            sent_mix: Mix::default(),
            clicks: Arc::default(),
            stems: STEM_DEFINITIONS
                .iter()
                .map(|(id, name)| AudioStem {
                    id: (*id).into(),
                    name: (*name).into(),
                    path: None,
                    duration_seconds: 0.0,
                    volume: 1.0,
                    muted: false,
                    solo: false,
                    pcm: None,
                    decoding: None,
                    waveform: None,
                })
                .collect(),
            duration_seconds: 0.0,
            is_playing: false,
            playhead_seconds: 0.0,
            last_update: Instant::now(),
            volume: 1.0,
            playback_speed: 1.0,
            loop_range: None,
            metronome_enabled: false,
            metronome_volume: 0.6,
            output_latency_ms: 0.0,
            last_error: None,
        }
    }

    pub fn load_file(&mut self, path: &Path, decoded_duration: f32) {
        self.stop();
        if let Err(error) = self.load_stem("song", path, decoded_duration) {
            self.last_error = Some(error);
        }
    }

    pub fn clear_stems(&mut self) {
        self.stop();
        for stem in &mut self.stems {
            stem.unload();
        }
        self.duration_seconds = 0.0;
        self.loop_range = None;
        self.last_error = None;
        self.refresh_mix();
    }

    /// Validates the file now and decodes it in the background. A stem loaded
    /// during playback joins the mix, already in position, once it is ready.
    pub fn load_stem(
        &mut self,
        id: &str,
        path: &Path,
        decoded_duration: f32,
    ) -> Result<(), String> {
        let declared = probe_audio_duration(path).map_err(|e| e.to_string())?;
        let stem = self
            .stems
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("Pista de audio desconocida")?;
        stem.path = Some(path.to_path_buf());
        stem.duration_seconds = if decoded_duration.is_finite() && decoded_duration > 0.0 {
            decoded_duration
        } else {
            declared
        };
        stem.pcm = None;
        stem.waveform = None;
        stem.decoding = Some(Decoding::start(path)?);
        self.recalculate_duration();
        self.refresh_mix();
        Ok(())
    }

    pub fn remove_stem(&mut self, id: &str) {
        if let Some(stem) = self.stems.iter_mut().find(|s| s.id == id) {
            stem.unload();
        }
        self.recalculate_duration();
        self.refresh_mix();
    }

    pub fn set_decoded_stem_duration(&mut self, id: &str, decoded_duration: f32) {
        if !decoded_duration.is_finite() || decoded_duration <= 0.0 {
            return;
        }
        if let Some(stem) = self.stems.iter_mut().find(|stem| stem.id == id) {
            stem.duration_seconds = decoded_duration;
            self.recalculate_duration();
        }
    }

    fn recalculate_duration(&mut self) {
        self.duration_seconds = self
            .stems
            .iter()
            .map(|s| s.duration_seconds)
            .fold(0.0, f32::max);
    }

    /// Collects finished decodes and reports whether any is still running.
    fn poll_decoding(&mut self) -> bool {
        let mut pending = false;
        let mut finished = false;
        for stem in &mut self.stems {
            let Some(decoding) = &stem.decoding else {
                continue;
            };
            let Some(result) = decoding.poll() else {
                pending = true;
                continue;
            };
            stem.decoding = None;
            finished = true;
            match result {
                Ok((pcm, waveform)) => {
                    stem.waveform = waveform.map(Arc::new);
                    stem.duration_seconds = pcm.duration_seconds();
                    stem.pcm = Some(Arc::new(pcm));
                }
                Err(error) => self.last_error = Some(format!("{}: {error}", stem.name)),
            }
        }
        if finished {
            self.recalculate_duration();
        }
        pending
    }

    /// Sends volumes, stems, speed, loop and metronome to the engine if changed.
    pub fn refresh_mix(&mut self) {
        let Some(engine) = &self.engine else {
            return;
        };
        let any_solo = self.stems.iter().any(|s| s.solo && s.path.is_some());
        let mix = Mix {
            stems: self
                .stems
                .iter()
                .filter_map(|stem| {
                    Some(StemMix {
                        pcm: Arc::clone(stem.pcm.as_ref()?),
                        gain: stem_gain(stem.volume, self.volume, stem.muted, stem.solo, any_solo),
                    })
                })
                .collect(),
            clicks: Arc::clone(&self.clicks),
            click_gain: if self.metronome_enabled {
                self.metronome_volume.clamp(0.0, 1.0) * self.volume * 0.25
            } else {
                0.0
            },
            speed: f64::from(self.playback_speed),
            loop_range: self
                .loop_range
                .filter(|(start, end)| end > start)
                .map(|(start, end)| (f64::from(start), f64::from(end))),
        };
        if !mix.same_as(&self.sent_mix) {
            engine.set_mix(mix.clone());
            self.sent_mix = mix;
        }
    }

    fn start_engine(&mut self) {
        self.refresh_mix();
        self.last_update = Instant::now();
        self.engine_started = self.engine.as_mut().map(|engine| {
            engine.start(f64::from(self.playhead_seconds));
            Instant::now()
        });
    }

    fn stop_engine(&mut self) {
        self.waiting_for_stems = false;
        self.engine_started = None;
        if let Some(engine) = &mut self.engine {
            engine.stop();
        }
    }

    pub fn play(&mut self) {
        if self.is_playing {
            return;
        }
        if self.duration_seconds > 0.0 && self.playhead_seconds >= self.duration_seconds {
            self.playhead_seconds = 0.0;
        }
        self.is_playing = true;
        self.waiting_for_stems = self.poll_decoding();
        if !self.waiting_for_stems {
            self.start_engine();
        }
    }
    pub fn pause(&mut self) {
        if !self.is_playing {
            return;
        }
        self.update();
        self.is_playing = false;
        self.stop_engine();
    }
    pub fn toggle_play_pause(&mut self) {
        if self.is_playing {
            self.pause();
        } else {
            self.play();
        }
    }
    pub fn stop(&mut self) {
        self.is_playing = false;
        self.stop_engine();
        self.playhead_seconds = 0.0;
        self.last_update = Instant::now();
    }
    pub fn seek(&mut self, target_seconds: f32) {
        if !target_seconds.is_finite() {
            return;
        }
        self.playhead_seconds = if self.duration_seconds > 0.0 {
            target_seconds.clamp(0.0, self.duration_seconds)
        } else {
            target_seconds.max(0.0)
        };
        self.last_update = Instant::now();
        if self.is_playing && !self.waiting_for_stems {
            self.start_engine();
        }
    }
    pub fn set_volume(&mut self, volume: f32) {
        if volume.is_finite() {
            self.volume = volume.clamp(0.0, 1.0);
            self.refresh_mix();
        }
    }
    pub fn set_speed(&mut self, speed: f32) {
        if !speed.is_finite() {
            return;
        }
        self.update();
        self.playback_speed = speed.clamp(0.25, 2.0);
        self.refresh_mix();
    }
    pub fn set_loop(&mut self, range: Option<(f32, f32)>) {
        self.loop_range =
            range.filter(|(a, b)| a.is_finite() && b.is_finite() && *a >= 0.0 && *b > *a);
    }
    /// Beats of the whole song, in order. The engine places each click on its
    /// exact sample, so the UI frame rate does not affect the metronome.
    pub fn set_metronome_clicks(&mut self, clicks: Vec<MetronomeClick>) {
        if *self.clicks != clicks {
            self.clicks = Arc::new(clicks);
        }
        self.refresh_mix();
    }
    pub fn update(&mut self) -> bool {
        let now = Instant::now();
        let delta = now.duration_since(self.last_update).as_secs_f32();
        self.last_update = now;
        let decoding = self.poll_decoding();
        self.refresh_mix();
        if !self.is_playing {
            return false;
        }
        if self.waiting_for_stems {
            if !decoding {
                self.waiting_for_stems = false;
                self.start_engine();
            }
            return false;
        }
        self.recover_lost_device(now);
        if let Some(engine) = self.engine.as_ref().filter(|_| self.engine_started.is_some()) {
            let latency = self.output_latency_ms.clamp(0.0, MAX_OUTPUT_LATENCY_MS) / 1000.0;
            if let Some(position) = engine.position(now, Duration::from_secs_f32(latency)) {
                // Device wake-ups jitter slightly; only a loop moves backwards.
                let position = position as f32;
                if position > self.playhead_seconds || self.loop_range.is_some() {
                    self.playhead_seconds = position;
                }
            }
        } else {
            // No audio device: simulate the transport with the system clock.
            self.playhead_seconds += delta * self.playback_speed;
            if let Some((start, end)) = self.loop_range {
                if self.playhead_seconds >= end {
                    self.seek(start);
                    return false;
                }
            }
        }
        if self.duration_seconds > 0.0 && self.playhead_seconds >= self.duration_seconds {
            self.stop();
            return true;
        }
        false
    }

    fn recover_lost_device(&mut self, now: Instant) {
        let (Some(engine), Some(started)) = (&self.engine, self.engine_started) else {
            return;
        };
        // A browser starts sound when it is ready, not when asked.
        let silent = cfg!(not(target_arch = "wasm32"))
            && engine.position(now, Duration::ZERO).is_none()
            && now.duration_since(started) > DEVICE_START_TIMEOUT;
        if !engine.failed() && !silent {
            return;
        }
        // Unplugged or switched off: continue on whatever output is available.
        self.engine = None;
        self.engine_started = None;
        self.sent_mix = Mix::default();
        if !silent {
            self.engine = open_engine();
        }
        if self.engine.is_some() {
            self.start_engine();
        } else {
            self.last_error = Some("Se perdió el dispositivo de salida de audio".into());
        }
    }
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_is_reported_once_and_manual_stop_or_loop_does_not_report_it() {
        let mut player = AudioPlayer::new();
        player.duration_seconds = 5.0;
        player.playhead_seconds = 5.0;
        player.is_playing = true;
        assert!(player.update());
        assert_eq!(player.playhead_seconds, 0.0);
        assert!(!player.update());

        player.stop();
        assert!(!player.update());
        player.playhead_seconds = 5.0;
        player.loop_range = Some((1.0, 5.0));
        player.is_playing = true;
        assert!(!player.update());
        assert_eq!(player.playhead_seconds, 1.0);
    }

    /// Silent, so the check can run on a developer machine.
    fn silent_wav(name: &str, seconds: u32) -> PathBuf {
        let data = seconds * 8_000 * 2;
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(8_000u32.to_le_bytes());
        bytes.extend(16_000u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend(data.to_le_bytes());
        bytes.resize(bytes.len() + data as usize, 0);
        let path = std::env::temp_dir().join(format!("{name}-{}.wav", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn play_waits_for_decoding_and_seeking_does_not_push_the_playhead_ahead() {
        let path = silent_wav("editor-transport", 300);
        let mut player = AudioPlayer::new();
        for id in ["song", "guitar", "drums"] {
            player.load_stem(id, &path, 0.0).unwrap();
        }
        assert_eq!(player.duration_seconds, 300.0);
        player.play();
        while player.waiting_for_stems {
            assert_eq!(player.playhead_seconds, 0.0);
            std::thread::sleep(Duration::from_millis(1));
            player.update();
        }
        assert!(player.stems.iter().filter(|stem| stem.pcm.is_some()).count() == 3);
        for target in [280.0, 10.0, 200.0] {
            let before = Instant::now();
            player.seek(target);
            player.update();
            let ahead = player.playhead_seconds - target;
            assert!(ahead >= 0.0 && ahead <= before.elapsed().as_secs_f32());
        }
        player.pause();
        let paused = player.playhead_seconds;
        player.update();
        assert_eq!(player.playhead_seconds, paused);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn unreadable_files_are_rejected_without_replacing_the_stem() {
        let path = std::env::temp_dir().join(format!("editor-bad-{}.wav", std::process::id()));
        std::fs::write(&path, b"not audio").unwrap();
        let mut player = AudioPlayer::new();
        assert!(player.load_stem("song", &path, 0.0).is_err());
        assert!(player.stems.iter().all(|stem| stem.path.is_none()));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn solo_mute_and_master_gain_follow_mixer_rules() {
        assert_eq!(stem_gain(0.5, 0.8, false, false, false), 0.4);
        assert_eq!(stem_gain(1.0, 1.0, false, false, true), 0.0);
        assert_eq!(stem_gain(0.5, 1.0, false, true, true), 0.5);
        assert_eq!(stem_gain(1.0, 1.0, true, true, true), 0.0);
        assert_eq!(stem_id_from_path(Path::new("lead_guitar.wav")), "guitar");
    }
}
