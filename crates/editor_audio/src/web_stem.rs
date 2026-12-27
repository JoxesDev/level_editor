//! Stems in the browser. A worker decodes them and their samples go straight
//! to the audio thread: a phone cannot afford a second copy next to the UI.
use crate::decoder::{decode_packets, AudioError, WaveformData, WaveformPeak};
use editor_platform::web::JobResult;
use js_sys::{Array, Float32Array, Int16Array};
use std::{
    cell::{Cell, RefCell},
    path::Path,
};
use wasm_bindgen::prelude::*;

pub struct StemPcm {
    pub sample_rate: u32,
    pub channels: usize,
    frames: usize,
    pub(crate) id: u32,
    /// Present until the audio thread takes them.
    pub(crate) samples: RefCell<Option<Int16Array>>,
}

impl StemPcm {
    pub fn duration_seconds(&self) -> f32 {
        self.frames as f32 / self.sample_rate.max(1) as f32
    }
}

impl Drop for StemPcm {
    fn drop(&mut self) {
        crate::web_engine::release_stem(self.id);
    }
}

/// Peaks of `sample_rate / hz` samples, as in `generate_waveform`.
struct Peaks {
    size: usize,
    filled: usize,
    current: [f32; 2],
    values: Vec<f32>,
}

impl Peaks {
    fn new(sample_rate: u32, hz: u32) -> Self {
        Self {
            size: (sample_rate / hz).max(1) as usize,
            filled: 0,
            current: [0.0; 2],
            values: Vec::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        self.current = [self.current[0].min(sample), self.current[1].max(sample)];
        self.filled += 1;
        if self.filled == self.size {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if self.filled > 0 {
            self.values.extend(self.current);
            self.current = [0.0; 2];
            self.filled = 0;
        }
    }
}

/// Worker side: samples and both waveform resolutions from a single decode.
pub fn decode(path: &Path) -> Result<(String, Array), String> {
    let mut rate = 0;
    let mut channels = 0;
    let mut samples: Vec<i16> = Vec::new();
    let mut peaks: Option<[Peaks; 2]> = None;
    let declared = crate::decoder::probe_audio_duration(path).map_err(|e| e.to_string())?;
    decode_packets(path, |packet_rate, packet_channels, packet| {
        let peaks = peaks.get_or_insert_with(|| {
            rate = packet_rate;
            channels = packet_channels.min(2);
            // Growing by doubling would need twice the memory at the end.
            samples.reserve((f64::from(declared) * f64::from(rate)) as usize * channels + 8192);
            [Peaks::new(rate, 100), Peaks::new(rate, 1000)]
        });
        for frame in packet.chunks_exact(packet_channels) {
            for sample in &frame[..channels] {
                samples.push((sample * 32768.0).round() as i16);
            }
            let mono = frame.iter().sum::<f32>() / packet_channels as f32;
            for peaks in peaks.iter_mut() {
                peaks.push(mono);
            }
        }
    })
    .map_err(|e| e.to_string())?;
    let Some(mut peaks) = peaks.filter(|_| !samples.is_empty() && rate > 0) else {
        return Err(AudioError::NoSamples.to_string());
    };
    let frames = samples.len() / channels;
    let buffers = Array::of1(&Int16Array::from(&samples[..]));
    drop(samples);
    for peaks in &mut peaks {
        peaks.flush();
        buffers.push(&Float32Array::from(&peaks.values[..]));
    }
    Ok((format!("{rate} {channels} {frames}"), buffers))
}

/// UI side of [`decode`].
pub(crate) fn receive(result: JobResult) -> Result<(StemPcm, WaveformData), String> {
    thread_local!(static NEXT_ID: Cell<u32> = const { Cell::new(1) });
    let header: Vec<u32> = result
        .text
        .split(' ')
        .filter_map(|value| value.parse().ok())
        .collect();
    let ([rate, channels, frames], [samples, overview, detail]) =
        (&header[..], &result.buffers[..])
    else {
        return Err("la decodificación devolvió datos incompletos".into());
    };
    let peaks = |values: &JsValue| {
        Float32Array::new(values)
            .to_vec()
            .chunks_exact(2)
            .map(|peak| WaveformPeak {
                min: peak[0],
                max: peak[1],
            })
            .collect()
    };
    let pcm = StemPcm {
        sample_rate: *rate,
        channels: *channels as usize,
        frames: *frames as usize,
        id: NEXT_ID.with(|next| next.replace(next.get() + 1)),
        samples: RefCell::new(Some(Int16Array::new(samples))),
    };
    let waveform = WaveformData {
        duration_seconds: pcm.duration_seconds(),
        sample_rate: *rate,
        peaks_100hz: peaks(overview),
        peaks_1000hz: peaks(detail),
    };
    Ok((pcm, waveform))
}
