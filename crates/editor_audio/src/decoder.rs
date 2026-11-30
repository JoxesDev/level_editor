use std::fs::File;
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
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

pub fn decode_audio_file(path: &Path) -> Result<DecodedAudio, AudioError> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }

    // Match rodio's playback decoder: encoder delay/padding is not part of the
    // song clock. Otherwise MP3 analysis and waveform positions lag playback.
    let format_opts = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let metadata_opts = MetadataOptions::default();
    let probed =
        symphonia::default::get_probe().format(&hint, mss, &format_opts, &metadata_opts)?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or(AudioError::NoTrack)?;

    let track_id = track.id;
    let decoder_opts = DecoderOptions::default();
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &decoder_opts)?;

    let mut mono_samples = Vec::new();
    let mut sample_buffer: Option<SampleBuffer<f32>> = None;
    let mut sample_rate = 0;
    let mut channels = 0;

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
                if mono_samples.is_empty() {
                    sample_rate = spec.rate;
                    channels = channel_count as u32;
                }
                let needed = decoded.frames() * channel_count;
                if sample_buffer
                    .as_ref()
                    .is_none_or(|buffer| buffer.capacity() < needed)
                {
                    sample_buffer = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
                }
                let buffer = sample_buffer.as_mut().unwrap();
                buffer.copy_interleaved_ref(decoded);
                mono_samples.extend(
                    buffer
                        .samples()
                        .chunks_exact(channel_count)
                        .map(|frame| frame.iter().sum::<f32>() / channel_count as f32),
                );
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
        let num_buckets = (samples.len() + chunk_size - 1) / chunk_size;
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
    use rodio::Source;
    use std::io::BufReader;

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
        let playback = rodio::Decoder::new(BufReader::new(File::open(&path).unwrap())).unwrap();
        assert_eq!(analyzed.sample_rate, playback.sample_rate());
        let playback_frames = playback.count() / analyzed.channels as usize;
        assert_eq!(analyzed.mono_samples.len(), playback_frames);
        assert!((analyzed.duration_seconds - 0.330).abs() < 1.0 / analyzed.sample_rate as f32);
        let first_tone = analyzed
            .mono_samples
            .iter()
            .position(|sample| sample.abs() > 0.01)
            .unwrap();
        assert!((first_tone as f32 / analyzed.sample_rate as f32 - 0.08).abs() < 0.005);
        std::fs::remove_file(path).unwrap();
    }
}
