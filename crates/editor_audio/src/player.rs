use log::warn;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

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
    sink: Option<Sink>,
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
    _stream: Option<OutputStream>,
    stream_handle: Option<OutputStreamHandle>,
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
    last_metronome_beat: Option<i64>,
    pub last_error: Option<String>,
}

impl AudioPlayer {
    pub fn new() -> Self {
        let (stream, handle) = match OutputStream::try_default() {
            Ok((stream, handle)) => (Some(stream), Some(handle)),
            Err(error) => {
                warn!("Audio no disponible: {error}");
                (None, None)
            }
        };
        Self {
            _stream: stream,
            stream_handle: handle,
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
                    sink: None,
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
            last_metronome_beat: None,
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
            stem.path = None;
            stem.duration_seconds = 0.0;
            stem.muted = false;
            stem.solo = false;
            stem.volume = 1.0;
        }
        self.duration_seconds = 0.0;
        self.loop_range = None;
        self.last_error = None;
    }

    pub fn load_stem(
        &mut self,
        id: &str,
        path: &Path,
        decoded_duration: f32,
    ) -> Result<(), String> {
        let decoder = Decoder::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?))
            .map_err(|e| e.to_string())?;
        let duration = if decoded_duration.is_finite() && decoded_duration > 0.0 {
            decoded_duration
        } else {
            decoder
                .total_duration()
                .map_or(0.0, |duration| duration.as_secs_f32())
        };
        let stem = self
            .stems
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or("Pista de audio desconocida")?;
        stem.path = Some(path.to_path_buf());
        stem.duration_seconds = duration;
        stem.sink = None;
        self.recalculate_duration();
        if self.is_playing {
            self.restart_sinks();
        }
        Ok(())
    }

    pub fn remove_stem(&mut self, id: &str) {
        if let Some(stem) = self.stems.iter_mut().find(|s| s.id == id) {
            stem.sink = None;
            stem.path = None;
            stem.duration_seconds = 0.0;
            stem.muted = false;
            stem.solo = false;
            stem.volume = 1.0;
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

    fn restart_sinks(&mut self) {
        for stem in &mut self.stems {
            stem.sink = None;
        }
        let Some(handle) = &self.stream_handle else {
            return;
        };
        let any_solo = self.stems.iter().any(|s| s.solo && s.path.is_some());
        for stem in &mut self.stems {
            let Some(path) = &stem.path else {
                continue;
            };
            if stem.duration_seconds > 0.0 && self.playhead_seconds >= stem.duration_seconds {
                continue;
            }
            let result = (|| -> Result<Sink, String> {
                let file = File::open(path).map_err(|e| e.to_string())?;
                let decoder = Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
                let sink = Sink::try_new(handle).map_err(|e| e.to_string())?;
                sink.pause();
                sink.set_volume(stem_gain(
                    stem.volume,
                    self.volume,
                    stem.muted,
                    stem.solo,
                    any_solo,
                ));
                sink.set_speed(self.playback_speed);
                // Every source starts from the same transport position, including
                // decoders without a native random-access seek implementation.
                sink.append(
                    decoder.skip_duration(Duration::from_secs_f32(self.playhead_seconds.max(0.0))),
                );
                Ok(sink)
            })();
            match result {
                Ok(sink) => stem.sink = Some(sink),
                Err(error) => self.last_error = Some(format!("{}: {error}", stem.name)),
            }
        }
        // Queue all sources before starting them on the shared output stream.
        for stem in &self.stems {
            if let Some(sink) = &stem.sink {
                sink.play();
            }
        }
    }

    pub fn refresh_mix(&mut self) {
        let any_solo = self.stems.iter().any(|s| s.solo && s.path.is_some());
        for stem in &self.stems {
            if let Some(sink) = &stem.sink {
                sink.set_volume(stem_gain(
                    stem.volume,
                    self.volume,
                    stem.muted,
                    stem.solo,
                    any_solo,
                ));
            }
        }
    }

    pub fn play(&mut self) {
        if self.is_playing {
            return;
        }
        if self.duration_seconds > 0.0 && self.playhead_seconds >= self.duration_seconds {
            self.playhead_seconds = 0.0;
        }
        self.restart_sinks();
        self.last_update = Instant::now();
        self.last_metronome_beat = None;
        self.is_playing = true;
    }
    pub fn pause(&mut self) {
        if !self.is_playing {
            return;
        }
        self.update();
        self.is_playing = false;
        for stem in &mut self.stems {
            stem.sink = None;
        }
        self.last_metronome_beat = None;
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
        for stem in &mut self.stems {
            stem.sink = None;
        }
        self.playhead_seconds = 0.0;
        self.last_metronome_beat = None;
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
        self.last_metronome_beat = None;
        if self.is_playing {
            self.restart_sinks();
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
        for stem in &self.stems {
            if let Some(sink) = &stem.sink {
                sink.set_speed(self.playback_speed);
            }
        }
    }
    pub fn set_loop(&mut self, range: Option<(f32, f32)>) {
        self.loop_range =
            range.filter(|(a, b)| a.is_finite() && b.is_finite() && *a >= 0.0 && *b > *a);
    }
    pub fn update_metronome(&mut self, beat_index: i64, accent: bool) {
        if !self.is_playing || !self.metronome_enabled {
            self.last_metronome_beat = None;
            return;
        }
        if self.last_metronome_beat == Some(beat_index) {
            return;
        }
        self.last_metronome_beat = Some(beat_index);
        if let Some(handle) = &self.stream_handle {
            let click = rodio::source::SineWave::new(if accent { 1320.0 } else { 880.0 })
                .take_duration(Duration::from_millis(45))
                .fade_out(Duration::from_millis(35))
                .amplify(self.metronome_volume.clamp(0.0, 1.0) * self.volume * 0.25);
            if let Err(error) = handle.play_raw(click) {
                self.last_error = Some(error.to_string());
            }
        }
    }
    pub fn update(&mut self) -> bool {
        let now = Instant::now();
        let delta = now.duration_since(self.last_update).as_secs_f32();
        self.last_update = now;
        if !self.is_playing {
            return false;
        }
        self.playhead_seconds += delta * self.playback_speed;
        if let Some((start, end)) = self.loop_range {
            if self.playhead_seconds >= end {
                self.seek(start);
                return false;
            }
        }
        if self.duration_seconds > 0.0 && self.playhead_seconds >= self.duration_seconds {
            self.stop();
            return true;
        }
        false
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
    #[test]
    fn solo_mute_and_master_gain_follow_mixer_rules() {
        assert_eq!(stem_gain(0.5, 0.8, false, false, false), 0.4);
        assert_eq!(stem_gain(1.0, 1.0, false, false, true), 0.0);
        assert_eq!(stem_gain(0.5, 1.0, false, true, true), 0.5);
        assert_eq!(stem_gain(1.0, 1.0, true, true, true), 0.0);
        assert_eq!(stem_id_from_path(Path::new("lead_guitar.wav")), "guitar");
    }
}
