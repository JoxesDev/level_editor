use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("Error de E/S de audio: {0}")]
    Io(#[from] std::io::Error),
    #[error("Error de Symphonia: {0}")]
    Symphonia(#[from] SymphoniaError),
    #[error("No se encontró ninguna pista de audio admitida en el archivo")]
    NoTrack,
    #[error("No se encontraron muestras de audio en el archivo")]
    NoSamples,
}

#[derive(Debug, Clone, Default)]
pub struct WaveformPeak {
    pub min: f32,
    pub max: f32,
}

#[derive(Debug, Clone, Default)]
pub struct WaveformData {
    pub duration_seconds: f32,
    pub sample_rate: u32,
    pub peaks_100hz: Vec<WaveformPeak>, // 100 buckets/sec (overview)
    pub peaks_1000hz: Vec<WaveformPeak>, // 1000 buckets/sec (detailed)
}

impl WaveformData {
    pub fn peak_at(&self, seconds: f32, detailed: bool) -> Option<&WaveformPeak> {
        if !(0.0..self.duration_seconds).contains(&seconds) {
            return None;
        }
        let sample = f64::from(seconds) * f64::from(self.sample_rate);
        let bucket = |rate: u32| (sample / f64::from((self.sample_rate / rate).max(1))) as usize;
        if detailed {
            if let Some(peak) = self.peaks_1000hz.get(bucket(1000)) {
                return Some(peak);
            }
        }
        self.peaks_100hz.get(bucket(100))
    }
}

pub struct DecodedAudio {
    pub sample_rate: u32,
    pub channels: u32,
    pub duration_seconds: f32,
    pub mono_samples: Vec<f32>,
    pub waveform: WaveformData,
}

#[cfg(target_arch = "wasm32")]
pub use crate::web_stem::StemPcm;

/// Playback samples: interleaved mono or stereo at the file's own rate. 16 bits
/// keep eight full-length stems affordable in memory.
#[cfg(not(target_arch = "wasm32"))]
pub struct StemPcm {
    pub sample_rate: u32,
    pub channels: usize,
    pub samples: Vec<i16>,
}

#[cfg(not(target_arch = "wasm32"))]
impl StemPcm {
    pub fn duration_seconds(&self) -> f32 {
        (self.samples.len() / self.channels.max(1)) as f32 / self.sample_rate.max(1) as f32
    }

    fn frame(&self, index: usize) -> (f32, f32) {
        let at = index * self.channels;
        match self.samples.get(at..at + self.channels) {
            Some(frame) => (
                f32::from(frame[0]) / 32768.0,
                f32::from(frame[self.channels - 1]) / 32768.0,
            ),
            None => (0.0, 0.0),
        }
    }

    /// Interpolated stereo sample; silence outside the recording.
    pub(crate) fn sample_at(&self, seconds: f64) -> (f32, f32) {
        if seconds < 0.0 {
            return (0.0, 0.0);
        }
        let position = seconds * f64::from(self.sample_rate);
        let index = position as usize;
        let mix = (position - index as f64) as f32;
        let (left, right) = self.frame(index);
        let (next_left, next_right) = self.frame(index + 1);
        (
            left + (next_left - left) * mix,
            right + (next_right - right) * mix,
        )
    }
}

struct AudioFile {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
}

fn open_audio(path: &Path) -> Result<AudioFile, AudioError> {
    #[cfg(not(target_arch = "wasm32"))]
    let file = std::fs::File::open(path)?;
    #[cfg(target_arch = "wasm32")]
    let file = std::io::Cursor::new(editor_platform::fs::read_shared(path)?);
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }

    // Encoder delay/padding is not part of the song clock. Playback and
    // analysis share this reader, so both agree on where the song starts.
    let format_opts = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let metadata_opts = MetadataOptions::default();
    let format = symphonia::default::get_probe()
        .format(&hint, mss, &format_opts, &metadata_opts)?
        .format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or(AudioError::NoTrack)?;
    let track_id = track.id;
    let decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    Ok(AudioFile {
        format,
        decoder,
        track_id,
    })
}

/// Checks that a file is playable and returns its declared duration, or zero
/// when the container does not state one.
pub fn probe_audio_duration(path: &Path) -> Result<f32, AudioError> {
    let audio = open_audio(path)?;
    let params = audio.decoder.codec_params();
    Ok(match (params.n_frames, params.sample_rate) {
        (Some(frames), Some(rate)) if rate > 0 => (frames as f64 / f64::from(rate)) as f32,
        _ => 0.0,
    })
}

/// Feeds every decoded packet to `sink` as (sample rate, channels, interleaved).
pub(crate) fn decode_packets(
    path: &Path,
    mut sink: impl FnMut(u32, usize, &[f32]),
) -> Result<(), AudioError> {
    let AudioFile {
        mut format,
        mut decoder,
        track_id,
    } = open_audio(path)?;
    let mut sample_buffer: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(pkt) => pkt,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(AudioError::Symphonia(e)),
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) if decoded.frames() > 0 => {
                let spec = *decoded.spec();
                let channel_count = spec.channels.count();
                let needed = decoded.frames() * channel_count;
                if sample_buffer
                    .as_ref()
                    .is_none_or(|buffer| buffer.capacity() < needed)
                {
                    sample_buffer = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
                }
                let buffer = sample_buffer.as_mut().unwrap();
                buffer.copy_interleaved_ref(decoded);
                sink(spec.rate, channel_count, buffer.samples());
            }
            Ok(_) => {}
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::DecodeError(_)) => {
                // Recoverable packet decode error, continue
                continue;
            }
            Err(e) => return Err(AudioError::Symphonia(e)),
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn decode_stem_pcm(path: &Path) -> Result<StemPcm, AudioError> {
    let mut pcm = StemPcm {
        sample_rate: 0,
        channels: 0,
        samples: Vec::new(),
    };
    decode_packets(path, |rate, channels, samples| {
        if pcm.samples.is_empty() {
            pcm.sample_rate = rate;
            pcm.channels = channels.min(2);
        }
        let to_i16 = |sample: f32| (sample * 32768.0).round() as i16;
        for frame in samples.chunks_exact(channels) {
            pcm.samples.push(to_i16(frame[0]));
            if pcm.channels == 2 {
                pcm.samples.push(to_i16(frame[channels.min(2) - 1]));
            }
        }
    })?;
    if pcm.samples.is_empty() || pcm.sample_rate == 0 {
        return Err(AudioError::NoSamples);
    }
    pcm.samples.shrink_to_fit();
    Ok(pcm)
}

pub fn decode_audio_file(path: &Path) -> Result<DecodedAudio, AudioError> {
    let mut mono_samples = Vec::new();
    let mut sample_rate = 0;
    let mut channels = 0;
    decode_packets(path, |rate, channel_count, samples| {
        if mono_samples.is_empty() {
            sample_rate = rate;
            channels = channel_count as u32;
        }
        mono_samples.extend(
            samples
                .chunks_exact(channel_count)
                .map(|frame| frame.iter().sum::<f32>() / channel_count as f32),
        );
    })?;

    if mono_samples.is_empty() || sample_rate == 0 {
        return Err(AudioError::NoSamples);
    }
    let duration_seconds = mono_samples.len() as f32 / sample_rate as f32;

    let waveform = generate_waveform(&mono_samples, sample_rate, duration_seconds);

    Ok(DecodedAudio {
        sample_rate,
        channels,
        duration_seconds,
        mono_samples,
        waveform,
    })
}

fn generate_waveform(samples: &[f32], sample_rate: u32, duration_seconds: f32) -> WaveformData {
    if samples.is_empty() || sample_rate == 0 {
        return WaveformData::default();
    }

    let build_peaks = |target_hz: usize| -> Vec<WaveformPeak> {
        let chunk_size = (sample_rate as usize / target_hz).max(1);
        let num_buckets = samples.len().div_ceil(chunk_size);
        let mut peaks = Vec::with_capacity(num_buckets);

        for chunk in samples.chunks(chunk_size) {
            let mut min_val = 0.0f32;
            let mut max_val = 0.0f32;
            for &s in chunk {
                if s < min_val {
                    min_val = s;
                }
                if s > max_val {
                    max_val = s;
                }
            }
            peaks.push(WaveformPeak {
                min: min_val,
                max: max_val,
            });
        }
        peaks
    };

    let peaks_100hz = build_peaks(100);
    let peaks_1000hz = build_peaks(1000);

    WaveformData {
        duration_seconds,
        sample_rate,
        peaks_100hz,
        peaks_1000hz,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mp3_analysis_and_playback_share_the_gapless_song_clock() {
        // Synthetic 80 ms silence followed by a 250 ms tone, encoded with
        // explicit MP3 delay/padding metadata. No user audio is bundled.
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("editor-clock-{}-{nonce}.mp3", std::process::id()));
        std::fs::write(&path, include_bytes!("../tests/fixtures/clock-pulse.mp3")).unwrap();
        let analyzed = decode_audio_file(&path).unwrap();
        let playback = decode_stem_pcm(&path).unwrap();
        assert_eq!(analyzed.sample_rate, playback.sample_rate);
        assert_eq!(
            analyzed.mono_samples.len(),
            playback.samples.len() / playback.channels
        );
        assert_eq!(analyzed.duration_seconds, playback.duration_seconds());
        assert!((analyzed.duration_seconds - 0.330).abs() < 1.0 / analyzed.sample_rate as f32);
        let first_tone = analyzed
            .mono_samples
            .iter()
            .position(|sample| sample.abs() > 0.01)
            .unwrap();
        assert!((first_tone as f32 / analyzed.sample_rate as f32 - 0.08).abs() < 0.005);
        let first_heard = (0..playback.samples.len() / playback.channels)
            .position(|frame| playback.samples[frame * playback.channels].abs() > 327)
            .unwrap();
        assert!(first_heard.abs_diff(first_tone) <= 2);
        assert!((probe_audio_duration(&path).unwrap() - 0.330).abs() < 0.001);
        std::fs::remove_file(path).unwrap();
    }
}
