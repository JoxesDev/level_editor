use crate::pitch::calculate_rms;

const FRAME_SECONDS: f32 = 0.020;
const SILENT_FRAMES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StemRejection {
    OutsideAudio,
    Quiet,
}

#[derive(Debug, Clone, Copy)]
pub struct SupportedNote {
    pub end: f32,
    pub strength: f32,
    pub pitch_confirmed: bool,
}

pub struct StemEvidence<'a> {
    samples: &'a [f32],
    sample_rate: u32,
    levels: Vec<f32>,
    frame_seconds: f32,
    duration: f32,
    silence: f32,
}

impl<'a> StemEvidence<'a> {
    pub fn new(samples: &'a [f32], sample_rate: u32, use_bass_band: bool) -> Self {
        let sample_rate = sample_rate.max(1);
        let chunk = (sample_rate as f32 * FRAME_SECONDS).round().max(1.0) as usize;
        let frame_seconds = chunk as f32 / sample_rate as f32;
        let levels: Vec<_> = if use_bass_band {
            // Cascading the low-pass stages attenuates bright spill before the
            // envelope is estimated. The high-pass stage excludes DC and rumble.
            let low_alpha = 1.0 - (-std::f32::consts::TAU * 170.0 / sample_rate as f32).exp();
            let high_alpha = 1.0 - (-std::f32::consts::TAU * 22.0 / sample_rate as f32).exp();
            let (mut low, mut filtered, mut dc) = (0.0, 0.0, 0.0);
            samples
                .chunks(chunk)
                .map(|frame| {
                    let power = frame.iter().fold(0.0, |power, &sample| {
                        low += low_alpha * (sample - low);
                        filtered += low_alpha * (low - filtered);
                        dc += high_alpha * (filtered - dc);
                        power + (filtered - dc).powi(2)
                    });
                    (power / frame.len() as f32).sqrt()
                })
                .collect()
        } else {
            samples.chunks(chunk).map(calculate_rms).collect()
        };
        let mut ordered = levels.clone();
        ordered.sort_unstable_by(f32::total_cmp);
        let reference = ordered.get(ordered.len() * 9 / 10).copied().unwrap_or(0.0);
        Self {
            samples,
            sample_rate,
            levels,
            frame_seconds,
            duration: samples.len() as f32 / sample_rate as f32,
            silence: (reference * 0.045).max(0.0003),
        }
    }

    pub fn check(
        &self,
        start: f32,
        end: f32,
        expected_pitch: Option<u8>,
    ) -> Result<SupportedNote, StemRejection> {
        if !start.is_finite()
            || !end.is_finite()
            || start < -0.005
            || end <= start
            || start >= self.duration
        {
            return Err(StemRejection::OutsideAudio);
        }
        let start = start.max(0.0);
        let end = end.min(self.duration);
        // Sustained instruments can fade in after the score attack.
        let attack_window = ((end - start) * 0.4).clamp(0.09, 0.22);
        let search_end = (start + attack_window).min(end + 0.015).min(self.duration);
        let frames = self.frame_range((start - 0.015).max(0.0), search_end);
        let attack = self.levels[frames.clone()]
            .iter()
            .copied()
            .fold(0.0_f32, f32::max);
        if attack < self.silence {
            return Err(StemRejection::Quiet);
        }
        let pitch_strength = expected_pitch.and_then(|midi| self.pitch_strength(start, end, midi));
        let pitch_confirmed = expected_pitch.is_none() || pitch_strength.is_some();

        let floor = self.silence.max(attack * 0.075);
        let mut quiet = 0;
        let mut audible_end = end;
        for frame in self.frame_range(search_end, end) {
            if self.levels[frame] < floor {
                quiet += 1;
                if quiet >= SILENT_FRAMES {
                    audible_end = ((frame + 1 - quiet) as f32 * self.frame_seconds).max(start);
                    break;
                }
            } else {
                quiet = 0;
            }
        }
        if (3..SILENT_FRAMES).contains(&quiet) && end < self.duration {
            let end_frame = self.frame_range(search_end, end).end;
            audible_end = ((end_frame - quiet) as f32 * self.frame_seconds)
                .max(start)
                .min(end);
        }
        Ok(SupportedNote {
            end: audible_end,
            strength: pitch_strength.unwrap_or(attack),
            pitch_confirmed,
        })
    }

    pub fn has_audio_after(&self, seconds: f32) -> bool {
        let mut consecutive = 0;
        for &level in &self.levels[self.frame_range(seconds.max(0.0), self.duration)] {
            consecutive = if level >= self.silence {
                consecutive + 1
            } else {
                0
            };
            if consecutive >= 8 {
                return true;
            }
        }
        false
    }

    fn frame_range(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let start = ((from / self.frame_seconds).floor() as usize).min(self.levels.len());
        let end = ((to / self.frame_seconds).ceil() as usize).clamp(start, self.levels.len());
        start..end
    }

    fn pitch_strength(&self, start: f32, end: f32, midi: u8) -> Option<f32> {
        let frequency = 440.0 * 2.0_f64.powf((f64::from(midi) - 69.0) / 12.0);
        let duration = end - start;
        let length = duration.clamp(0.055, 0.14);
        let last_start = (duration - length + 0.025).max(0.005);
        let start_search = [
            start + 0.005,
            start + 0.045_f32.min(last_start),
            start + (duration * 0.25).min(0.18).min(last_start),
        ];
        start_search
            .into_iter()
            .filter_map(|onset| {
                let mut from = (onset * self.sample_rate as f32) as usize;
                let to = ((onset + length) * self.sample_rate as f32) as usize;
                let to = to.min(self.samples.len());
                from = from.min(to);
                let samples = &self.samples[from..to];
                let stride = (self.sample_rate / 16_000).max(1) as usize;
                let window: Vec<_> = samples
                    .chunks_exact(stride)
                    .map(|frame| {
                        frame.iter().map(|&sample| f64::from(sample)).sum::<f64>() / stride as f64
                    })
                    .collect();
                if window.len() < 128 {
                    return None;
                }
                let rate = f64::from(self.sample_rate) / stride as f64;
                let tapered: Vec<_> = window
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        value
                            * (0.5
                                - 0.5
                                    * (std::f64::consts::TAU * i as f64
                                        / (window.len() - 1) as f64)
                                        .cos())
                    })
                    .collect();
                let strength = |hz| goertzel(&tapered, rate, hz);
                let note = strength(frequency)
                    .max(strength(frequency * 0.988))
                    .max(strength(frequency * 1.012));
                let neighbor = strength(frequency * 0.94387).max(strength(frequency * 1.05946));
                let harmonic = strength(frequency * 2.0);
                let adjacent_harmonic =
                    strength(frequency * 1.88775).max(strength(frequency * 2.11893));
                let level = f64::from(calculate_rms(samples));
                let fundamental = note >= level * 0.045 && note >= neighbor * 1.12;
                let corroborated = note >= level * 0.018
                    && note >= neighbor * 0.92
                    && harmonic >= level * 0.08
                    && harmonic >= adjacent_harmonic * 1.35;
                (fundamental || corroborated).then_some((note + harmonic * 0.25) as f32)
            })
            .max_by(f32::total_cmp)
    }
}

fn goertzel(samples: &[f64], sample_rate: f64, frequency: f64) -> f64 {
    if frequency >= sample_rate * 0.5 {
        return 0.0;
    }
    let coefficient = 2.0 * (std::f64::consts::TAU * frequency / sample_rate).cos();
    let (mut latest, mut older) = (0.0, 0.0);
    for &sample in samples {
        let next = sample + coefficient * latest - older;
        older = latest;
        latest = next;
    }
    (latest * latest + older * older - coefficient * latest * older)
        .max(0.0)
        .sqrt()
        / samples.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_rejects_but_uncertain_pitch_still_provides_envelope_and_tail() {
        let rate = 8_000;
        let mut samples = vec![0.0; rate * 2];
        for (i, sample) in samples.iter_mut().enumerate().take(rate).skip(rate / 4) {
            *sample = 0.2 * (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin();
        }
        let stem = StemEvidence::new(&samples, rate as u32, false);
        assert_eq!(
            stem.check(1.3, 1.8, None).unwrap_err(),
            StemRejection::Quiet
        );
        let note = stem.check(0.3, 1.7, Some(69)).unwrap();
        assert!(note.pitch_confirmed);
        assert!((0.98..=1.04).contains(&note.end), "{}", note.end);
        let uncertain = stem.check(0.3, 1.7, Some(74)).unwrap();
        assert!(!uncertain.pitch_confirmed);
        assert_eq!(uncertain.end, note.end);
        let deferred = stem.check(0.10, 0.80, Some(69)).unwrap();
        assert!(deferred.end >= 0.79);
    }
}
