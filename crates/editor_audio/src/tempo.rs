//! Tempo detection, including tempo changes, from a decoded recording.
//!
//! Onset strength -> local tempo -> beat tracking -> fewest constant-tempo
//! sections that explain the beats. Sections share their boundary beat, exactly
//! like the tempo map of a chart, so the result can be applied without gaps.
use crate::fft::{transform, Complex};
use std::f32::consts::{PI, TAU};

const FRAMES_PER_SECOND: usize = 200;
const FFT: usize = 512;
const BANDS: usize = 24;
/// Bands below roughly 150 Hz: kick and bass, used to find the measure start.
const LOW_BANDS: usize = 5;
const FLUX_LAG: usize = 2;
const MIN_BPM: f32 = 50.0;
const MAX_BPM: f32 = 220.0;
const TEMPO_STEP: f32 = 1.005;
const TEMPO_WINDOW: usize = 8 * FRAMES_PER_SECOND;
const TEMPO_HOP: usize = FRAMES_PER_SECOND / 2;
const MIN_SECTION_BEATS: usize = 4;
/// Beats placed where nothing sounds barely influence the tempo.
const MIN_BEAT_WEIGHT: f64 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TempoSensitivity {
    /// One BPM for the whole song.
    Constant,
    /// Clear changes only; ignores the natural drift of live players.
    Low,
    Medium,
    /// Follows live playing closely, with many small changes.
    High,
}

impl TempoSensitivity {
    /// Timing deviation, in seconds, that is not worth a tempo change.
    fn tolerance(self) -> f64 {
        match self {
            Self::Constant | Self::Low => 0.025,
            Self::Medium => 0.012,
            Self::High => 0.006,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TempoSection {
    /// Index of the detected beat where this tempo starts.
    pub beat: usize,
    pub seconds: f64,
    pub bpm: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct TempoDetection {
    pub sections: Vec<TempoSection>,
    pub beat_count: usize,
    /// Detected beat, below four, that most likely opens a measure.
    pub downbeat: usize,
    /// 0 = the beats are a guess, 1 = every beat has a clear attack.
    pub confidence: f32,
}

impl TempoDetection {
    /// Time of a possibly fractional or negative beat index.
    pub fn beat_seconds(&self, beat: f64) -> f64 {
        let index = self
            .sections
            .partition_point(|section| section.beat as f64 <= beat)
            .saturating_sub(1);
        let section = &self.sections[index];
        section.seconds + (beat - section.beat as f64) * 60.0 / section.bpm
    }
}

/// `expected_bpm` settles which multiple of the pulse is the beat.
pub fn detect_tempo(
    samples: &[f32],
    sample_rate: u32,
    sensitivity: TempoSensitivity,
    expected_bpm: Option<f32>,
) -> Result<TempoDetection, String> {
    if sample_rate < 8_000 || samples.len() < sample_rate as usize * 5 {
        return Err("Se necesitan al menos 5 segundos de audio.".into());
    }
    let onsets = onset_strength(samples, sample_rate);
    if onsets.full.iter().all(|value| *value <= 0.0) {
        return Err("No se encontraron ataques: la pista está en silencio.".into());
    }
    let periods = local_periods(&onsets.full, expected_bpm);
    let frames = track_beats(&onsets.full, &periods);
    if frames.len() < 8 {
        return Err("No se encontraron suficientes pulsos.".into());
    }
    let mut beats: Vec<Beat> = frames
        .iter()
        .map(|frame| refine_beat(&onsets.full, *frame))
        .collect();
    repair_half_beat_slips(&onsets.full, &mut beats);
    let frames: Vec<_> = beats.iter().map(|beat| beat.frame()).collect();
    let knots = fit_sections(&beats, sensitivity);
    Ok(TempoDetection {
        sections: tidy_sections(&knots),
        beat_count: beats.len(),
        downbeat: find_downbeat(&onsets.low, &frames),
        confidence: confidence(&onsets.full, &frames),
    })
}

struct Onsets {
    full: Vec<f32>,
    low: Vec<f32>,
}

fn onset_strength(samples: &[f32], sample_rate: u32) -> Onsets {
    // Beats need no treble detail; analyse at about 22 kHz.
    let stride = (sample_rate as usize / 22_050).max(1);
    let rate = sample_rate as f32 / stride as f32;
    let audio: Vec<f32> = samples
        .chunks_exact(stride)
        .map(|chunk| chunk.iter().sum::<f32>() / stride as f32)
        .collect();
    let roots: Vec<_> = (0..FFT / 2)
        .map(|i| {
            let angle = -TAU * i as f32 / FFT as f32;
            Complex {
                re: angle.cos(),
                im: angle.sin(),
            }
        })
        .collect();
    let window: Vec<_> = (0..FFT)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / FFT as f32).cos())
        .collect();
    let edge = |band: usize| {
        let top = 10_000.0_f32.min(rate * 0.45);
        let hz = 30.0 * (top / 30.0).powf(band as f32 / BANDS as f32);
        (hz * FFT as f32 / rate).round() as usize
    };
    let mut from = 1;
    let bands: Vec<_> = (0..BANDS)
        .map(|band| {
            // Low bands are narrower than one bin: give each at least one.
            let to = edge(band + 1).max(from + 1).min(FFT / 2);
            let range = from..to;
            from = to;
            range
        })
        .collect();

    let count = audio.len() * FRAMES_PER_SECOND / rate as usize;
    let mut levels = vec![[0.0f32; BANDS]; count];
    let mut buffer = [Complex::default(); FFT];
    let mut peak = 0.0f32;
    for (frame, level) in levels.iter_mut().enumerate() {
        let centre = (frame as f64 * f64::from(rate) / FRAMES_PER_SECOND as f64).round() as isize;
        for (i, value) in buffer.iter_mut().enumerate() {
            let at = centre + i as isize - FFT as isize / 2;
            let sample = usize::try_from(at)
                .ok()
                .and_then(|at| audio.get(at))
                .copied()
                .unwrap_or(0.0);
            *value = Complex {
                re: sample * window[i],
                im: 0.0,
            };
        }
        transform(&mut buffer, &roots);
        for (value, bins) in level.iter_mut().zip(&bands) {
            let width = bins.len() as f32;
            let power: f32 = buffer[bins.clone()]
                .iter()
                .map(|bin| bin.re * bin.re + bin.im * bin.im)
                .sum();
            *value = (power / width).sqrt();
            peak = peak.max(*value);
        }
    }
    let gain = 1_000.0 / peak.max(1e-6);
    for value in levels.iter_mut().flatten() {
        *value = (1.0 + *value * gain).ln();
    }
    let flux = |bands: std::ops::Range<usize>| -> Vec<f32> {
        let mut flux = vec![0.0; count];
        for frame in FLUX_LAG..count {
            // The rise between two frames happened halfway between them.
            flux[frame - FLUX_LAG / 2] = bands
                .clone()
                .map(|band| (levels[frame][band] - levels[frame - FLUX_LAG][band]).max(0.0))
                .sum();
        }
        flux
    };
    Onsets {
        full: normalized(&flux(0..BANDS)),
        low: normalized(&flux(0..LOW_BANDS)),
    }
}

fn moving_average(values: &[f32], radius: usize) -> Vec<f32> {
    let mut sums = Vec::with_capacity(values.len() + 1);
    sums.push(0.0f64);
    for value in values {
        sums.push(sums.last().unwrap() + f64::from(*value));
    }
    (0..values.len())
        .map(|i| {
            let from = i.saturating_sub(radius);
            let to = (i + radius + 1).min(values.len());
            ((sums[to] - sums[from]) / (to - from) as f64) as f32
        })
        .collect()
}

/// Removes the local floor and levels loud and quiet passages.
fn normalized(flux: &[f32]) -> Vec<f32> {
    let floor = moving_average(flux, FRAMES_PER_SECOND / 5);
    let peaks: Vec<_> = flux.iter().zip(&floor).map(|(v, m)| (v - m).max(0.0)).collect();
    let squares: Vec<_> = peaks.iter().map(|v| v * v).collect();
    let local = moving_average(&squares, 3 * FRAMES_PER_SECOND);
    let overall = squares.iter().sum::<f32>() / squares.len().max(1) as f32;
    peaks
        .iter()
        .zip(local)
        .map(|(value, power)| value / power.max(overall * 0.05).sqrt().max(1e-6))
        .collect()
}

fn interpolate(values: &[f32], at: f32) -> f32 {
    let index = at as usize;
    let mix = at - index as f32;
    match (values.get(index), values.get(index + 1)) {
        (Some(a), Some(b)) => a + (b - a) * mix,
        _ => 0.0,
    }
}

/// Beat period in frames around every `TEMPO_HOP` frames.
fn local_periods(onsets: &[f32], expected_bpm: Option<f32>) -> Vec<f32> {
    let states = ((MAX_BPM / MIN_BPM).ln() / TEMPO_STEP.ln()) as usize + 1;
    let tempos: Vec<_> = (0..states)
        .map(|i| MIN_BPM * TEMPO_STEP.powi(i as i32))
        .collect();
    let period = |bpm: f32| 60.0 * FRAMES_PER_SECOND as f32 / bpm;
    let (centre, spread) = expected_bpm.map_or((120.0, 0.9), |bpm| (bpm, 0.18));
    let prior: Vec<_> = tempos
        .iter()
        .map(|bpm| -0.5 * ((bpm / centre).log2() / spread).powi(2))
        .collect();
    let smooth = moving_average(onsets, 2);
    let max_lag = (4.0 * period(MIN_BPM)) as usize + 2;
    let window: Vec<_> = (0..TEMPO_WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / TEMPO_WINDOW as f32).cos())
        .collect();

    // Undoes the shrinking overlap so long periods compete fairly.
    let overlap: Vec<f32> = (0..max_lag)
        .map(|lag| window[lag..].iter().zip(&window).map(|(a, b)| a * b).sum())
        .collect();

    let average_energy =
        smooth.iter().map(|value| value * value).sum::<f32>() / smooth.len().max(1) as f32;

    let steps = onsets.len().div_ceil(TEMPO_HOP);
    let mut scores = Vec::with_capacity(steps);
    for step in 0..steps {
        let start = (step * TEMPO_HOP) as isize - TEMPO_WINDOW as isize / 2;
        let framed: Vec<_> = window
            .iter()
            .enumerate()
            .map(|(i, weight)| {
                usize::try_from(start + i as isize)
                    .ok()
                    .and_then(|at| smooth.get(at))
                    .map_or(0.0, |value| value * weight)
            })
            .collect();
        let correlation: Vec<f32> = overlap
            .iter()
            .enumerate()
            .map(|(lag, overlap)| {
                let pairs = framed[lag..].iter().zip(&framed);
                pairs.map(|(a, b)| a * b).sum::<f32>() / overlap
            })
            .collect();
        // Near silence proves nothing, so there the tempo just carries on.
        let energy = correlation[0].max(average_energy * 0.3).max(1e-6);
            scores.push(
            tempos
                .iter()
                .zip(&prior)
                .map(|(bpm, prior)| {
                    let lag = period(*bpm);
                    let comb: f32 = (1..=4)
                        .map(|k| interpolate(&correlation, lag * k as f32))
                        .sum::<f32>()
                        / 4.0;
                    8.0 * comb / energy + prior
                })
                .collect::<Vec<_>>(),
        );
    }

    // A tempo may drift cheaply or jump at a fixed price. Jumps to a multiple
    // are far more often a change of rhythm than of tempo.
    let transition = |distance: usize| {
        let distance = distance as f32;
        let octaves = distance * TEMPO_STEP.log2();
        let multiple = [(1.0f32, 6.0), (0.585, 3.0), (0.415, 3.0)]
            .iter()
            .find(|(ratio, _)| (octaves - ratio).abs() < 0.02)
            .map_or(0.0, |(_, price)| *price);
        (distance * 0.18).min(4.0) + multiple
    };
    let transitions: Vec<_> = (0..states).map(transition).collect();
    let mut best = scores[0].clone();
    let mut previous = Vec::with_capacity(steps);
    for score in &scores[1..] {
        let mut links = Vec::with_capacity(states);
        let next = (0..states)
            .map(|to| {
                let (from, value) = (0..states)
                    .map(|from| (from, best[from] - transitions[from.abs_diff(to)]))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                links.push(from);
                value + score[to]
            })
            .collect();
        best = next;
        previous.push(links);
    }
    let mut state = (0..states)
        .max_by(|a, b| best[*a].total_cmp(&best[*b]))
        .unwrap();
    let mut path = vec![state];
    for links in previous.iter().rev() {
        state = links[state];
        path.push(state);
    }
    path.iter().rev().map(|state| period(tempos[*state])).collect()
}

/// Dynamic-programming beat tracker that follows the local period.
fn track_beats(onsets: &[f32], periods: &[f32]) -> Vec<usize> {
    const TIGHTNESS: f32 = 100.0;
    let smooth = moving_average(onsets, 2);
    let mut total = vec![0.0f32; onsets.len()];
    let mut link = vec![usize::MAX; onsets.len()];
    for frame in 0..onsets.len() {
        let period = periods[(frame / TEMPO_HOP).min(periods.len() - 1)];
        let nearest = (period * 0.6) as usize;
        let farthest = (period * 1.6) as usize;
        let mut best = 0.0;
        if frame >= nearest {
            for before in frame.saturating_sub(farthest)..=frame - nearest {
                let stretch = ((frame - before) as f32 / period).ln();
                let score = total[before] - TIGHTNESS * stretch * stretch;
                if score > best {
                    best = score;
                    link[frame] = before;
                }
            }
        }
        total[frame] = smooth[frame] + best;
    }
    let tail = periods.last().copied().unwrap_or(100.0) as usize;
    let mut at = (onsets.len().saturating_sub(tail)..onsets.len())
        .max_by(|a, b| total[*a].total_cmp(&total[*b]))
        .unwrap_or(0);
    let mut beats = vec![at];
    while link[at] != usize::MAX {
        at = link[at];
        beats.push(at);
    }
    beats.reverse();
    beats
}

#[derive(Clone, Copy, Debug)]
struct Beat {
    seconds: f64,
    weight: f64,
}

impl Beat {
    fn frame(&self) -> usize {
        (self.seconds * FRAMES_PER_SECOND as f64).round().max(0.0) as usize
    }
}

/// Weighted line through beats `range`: (seconds at `at`, period, rms error).
fn line_through(beats: &[Beat], range: std::ops::Range<usize>, at: f64) -> (f64, f64, f64) {
    let (mut w, mut x, mut y, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in range.clone() {
        let (beat, dx) = (beats[i], i as f64 - at);
        w += beat.weight;
        x += beat.weight * dx;
        y += beat.weight * beat.seconds;
        xx += beat.weight * dx * dx;
        xy += beat.weight * dx * beat.seconds;
    }
    let period = (w * xy - x * y) / (w * xx - x * x).max(1e-12);
    let start = (y - period * x) / w;
    let error: f64 = range
        .map(|i| {
            let residual = beats[i].seconds - start - period * (i as f64 - at);
            beats[i].weight * residual * residual
        })
        .sum();
    (start, period, (error / w).sqrt())
}

/// A passage of even eighth notes can be tracked off the beat until the drums
/// enter; the tracker then slides half a beat, which would look like a short
/// tempo change. Moves the ambiguous side onto the beat of the clear one.
/// Passages with a clear beat stay put, so real odd measures survive.
fn repair_half_beat_slips(onsets: &[f32], beats: &mut [Beat]) {
    const SIDE: usize = 12;
    const GAP: usize = 6;
    const AMBIGUOUS: f32 = 0.6;
    let mut from = SIDE;
    while from + GAP + SIDE <= beats.len() {
        let slip = |i: usize| {
            let middle = i as f64 + GAP as f64 / 2.0;
            let (before, period_a, error_a) = line_through(beats, i - SIDE..i, middle);
            let (after, period_b, error_b) = line_through(beats, i + GAP..i + GAP + SIDE, middle);
            let period = (period_a + period_b) / 2.0;
            let shift = after - before;
            let even = error_a.max(error_b) < period * 0.06
                && (period_a / period_b).ln().abs() < 0.05;
            let distance = (shift.abs() / period - 0.5).abs();
            (even && distance < 0.12).then_some((distance, i, shift))
        };
        let last = beats.len() - GAP - SIDE;
        let Some(first) = (from..=last).find(|i| slip(*i).is_some()) else {
            return;
        };
        let (_, at, shift) = (first..=(first + GAP).min(last))
            .filter_map(slip)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        // (what moving this side loses, how strong its off-beats are)
        let side = |range: std::ops::Range<usize>| {
            let (mut on, mut off) = (0.0f32, 0.0f32);
            for pair in beats[range].windows(2) {
                on += near(onsets, pair[0].frame());
                off += near(onsets, (pair[0].frame() + pair[1].frame()) / 2);
            }
            (on - off, off / on.max(1e-6))
        };
        let before = side(0..at);
        let after = side(at + GAP..beats.len());
        let (moved, shift, ratio) = if before.0 <= after.0 {
            (0..at, shift, before.1)
        } else {
            (at + GAP..beats.len(), -shift, after.1)
        };
        if ratio >= AMBIGUOUS {
            for beat in &mut beats[moved] {
                let target = Beat {
                    seconds: beat.seconds + shift,
                    weight: 0.0,
                };
                *beat = refine_beat(onsets, target.frame());
            }
            let (start, end) = (beats[at - 1].seconds, beats[at + GAP].seconds);
            for k in 0..GAP {
                let mix = (k + 1) as f64 / (GAP + 1) as f64;
                let target = Beat {
                    seconds: start + (end - start) * mix,
                    weight: 0.0,
                };
                beats[at + k] = refine_beat(onsets, target.frame());
            }
        }
        from = at + GAP;
    }
}

/// Moves a beat to the attack next to it, with sub-frame precision.
fn refine_beat(onsets: &[f32], frame: usize) -> Beat {
    let from = frame.saturating_sub(5).max(1);
    let to = (frame + 6).min(onsets.len().saturating_sub(1));
    let Some(peak) = (from..to).max_by(|a, b| onsets[*a].total_cmp(&onsets[*b])) else {
        return Beat {
            seconds: frame as f64 / FRAMES_PER_SECOND as f64,
            weight: MIN_BEAT_WEIGHT,
        };
    };
    let (a, b, c) = (onsets[peak - 1], onsets[peak], onsets[peak + 1]);
    let curve = a - 2.0 * b + c;
    let shift = if b >= a && b >= c && curve < 0.0 {
        0.5 * (a - c) / curve
    } else {
        0.0
    };
    Beat {
        seconds: (peak as f64 + f64::from(shift)) / FRAMES_PER_SECOND as f64,
        weight: f64::from(b / 3.0).powi(2).clamp(MIN_BEAT_WEIGHT, 1.0),
    }
}

/// Weighted least-squares line cost of any beat range in constant time.
struct LineCost {
    sums: Vec<[f64; 6]>,
}

impl LineCost {
    fn new(beats: &[Beat], weights: &[f64]) -> Self {
        // Centring keeps the products small enough for exact differences.
        let pace = (beats[beats.len() - 1].seconds - beats[0].seconds) / (beats.len() - 1) as f64;
        let mut sums = vec![[0.0; 6]];
        for (i, (beat, w)) in beats.iter().zip(weights).enumerate() {
            let x = i as f64;
            let y = beat.seconds - beats[0].seconds - pace * x;
            let last = sums[i];
            let add = [*w, w * x, w * y, w * x * x, w * x * y, w * y * y];
            sums.push(std::array::from_fn(|k| last[k] + add[k]));
        }
        Self { sums }
    }

    /// Both ends included.
    fn cost(&self, from: usize, to: usize) -> f64 {
        let s: [f64; 6] = std::array::from_fn(|k| self.sums[to + 1][k] - self.sums[from][k]);
        let [w, x, y, xx, xy, yy] = s;
        let (cxx, cxy, cyy) = (xx - x * x / w, xy - x * y / w, yy - y * y / w);
        if cxx <= 1e-12 {
            return cyy.max(0.0);
        }
        (cyy - cxy * cxy / cxx).max(0.0)
    }
}

/// Times of the given knots for the best continuous piecewise-linear fit.
fn fit_knots(beats: &[Beat], weights: &[f64], knots: &[usize]) -> Vec<f64> {
    let n = knots.len();
    let (mut diagonal, mut upper, mut right) = (vec![1e-9; n], vec![0.0; n], vec![0.0; n]);
    for (k, knot) in knots.iter().enumerate() {
        right[k] = 1e-9 * beats[*knot].seconds;
    }
    let mut section = 0;
    for (i, (beat, w)) in beats.iter().zip(weights).enumerate() {
        while section + 2 < n && i >= knots[section + 1] {
            section += 1;
        }
        let span = (knots[section + 1] - knots[section]) as f64;
        let b = (i - knots[section]) as f64 / span;
        let a = 1.0 - b;
        diagonal[section] += w * a * a;
        diagonal[section + 1] += w * b * b;
        upper[section] += w * a * b;
        right[section] += w * a * beat.seconds;
        right[section + 1] += w * b * beat.seconds;
    }
    for k in 1..n {
        let factor = upper[k - 1] / diagonal[k - 1];
        diagonal[k] -= factor * upper[k - 1];
        right[k] -= factor * right[k - 1];
    }
    let mut times = vec![0.0; n];
    for k in (0..n).rev() {
        let next = if k + 1 < n { upper[k] * times[k + 1] } else { 0.0 };
        times[k] = (right[k] - next) / diagonal[k];
    }
    times
}

fn residuals(beats: &[Beat], knots: &[usize], times: &[f64]) -> Vec<f64> {
    let mut section = 0;
    beats
        .iter()
        .enumerate()
        .map(|(i, beat)| {
            while section + 2 < knots.len() && i >= knots[section + 1] {
                section += 1;
            }
            let span = (knots[section + 1] - knots[section]) as f64;
            let b = (i - knots[section]) as f64 / span;
            beat.seconds - (times[section] * (1.0 - b) + times[section + 1] * b)
        })
        .collect()
}

/// Fewest sections whose beats stay within the tolerance: (beat, seconds).
fn fit_sections(beats: &[Beat], sensitivity: TempoSensitivity) -> Vec<(usize, f64)> {
    let last = beats.len() - 1;
    let tolerance = sensitivity.tolerance();
    let penalty = 4.0 * (beats.len() as f64).ln() * tolerance * tolerance;
    let mut weights: Vec<_> = beats.iter().map(|beat| beat.weight).collect();
    let mut knots = vec![0, last];
    let mut times = fit_knots(beats, &weights, &knots);
    // Syncopated or misplaced beats must not bend the tempo: each round trusts
    // less the beats that the previous fit could not explain.
    for round in 0..4 {
        if sensitivity != TempoSensitivity::Constant {
            knots = partition(&LineCost::new(beats, &weights), last, penalty);
            prune(beats, &weights, &mut knots, penalty);
        }
        times = fit_knots(beats, &weights, &knots);
        if round == 3 {
            break;
        }
        let limit = tolerance.max(0.012) * 2.0;
        for ((weight, beat), residual) in weights
            .iter_mut()
            .zip(beats)
            .zip(residuals(beats, &knots, &times))
        {
            *weight = beat.weight / (1.0 + (residual / limit).powi(4));
        }
    }
    knots.into_iter().zip(times).collect()
}

fn partition(cost: &LineCost, last: usize, penalty: f64) -> Vec<usize> {
    let mut best = vec![f64::INFINITY; last + 1];
    let mut link = vec![0; last + 1];
    best[0] = 0.0;
    for to in MIN_SECTION_BEATS.min(last)..=last {
        for from in 0..=to.saturating_sub(MIN_SECTION_BEATS) {
            let total = best[from] + cost.cost(from, to) + penalty;
            if total < best[to] {
                best[to] = total;
                link[to] = from;
            }
        }
    }
    let mut knots = vec![last];
    let mut at = last;
    while at > 0 {
        at = link[at];
        knots.push(at);
    }
    knots.reverse();
    knots
}

/// Drops boundaries that stop paying for themselves once sections must meet.
fn prune(beats: &[Beat], weights: &[f64], knots: &mut Vec<usize>, penalty: f64) {
    let error = |knots: &[usize]| -> f64 {
        let times = fit_knots(beats, weights, knots);
        residuals(beats, knots, &times)
            .iter()
            .zip(weights)
            .map(|(r, w)| r * r * w)
            .sum()
    };
    let mut current = error(knots);
    while knots.len() > 2 {
        let (index, cost) = (1..knots.len() - 1)
            .map(|index| {
                let mut fewer = knots.clone();
                fewer.remove(index);
                (index, error(&fewer))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        if cost - current >= penalty {
            break;
        }
        knots.remove(index);
        current = cost;
    }
}

/// Prefers round BPM values whenever they keep every boundary in place.
fn tidy_sections(knots: &[(usize, f64)]) -> Vec<TempoSection> {
    const ALLOWED_ERROR: f64 = 0.004;
    let mut start = knots[0].1;
    knots
        .windows(2)
        .map(|pair| {
            let beats = (pair[1].0 - pair[0].0) as f64;
            let exact = 60.0 * beats / (pair[1].1 - start).max(1e-3);
            let bpm = [1.0, 2.0, 10.0, 100.0]
                .iter()
                .map(|steps| (exact * steps).round() / steps)
                .find(|bpm| (start + beats * 60.0 / bpm - pair[1].1).abs() <= ALLOWED_ERROR)
                .unwrap_or((exact * 1_000.0).round() / 1_000.0);
            let section = TempoSection {
                beat: pair[0].0,
                seconds: start,
                bpm,
            };
            start += beats * 60.0 / bpm;
            section
        })
        .collect()
}

fn near(values: &[f32], frame: usize) -> f32 {
    let frame = frame.min(values.len().saturating_sub(1));
    values[frame.saturating_sub(3)..(frame + 4).min(values.len())]
        .iter()
        .copied()
        .fold(0.0, f32::max)
}

fn find_downbeat(low: &[f32], beats: &[usize]) -> usize {
    let mut strength = [0.0f32; 4];
    for (i, frame) in beats.iter().enumerate() {
        strength[i % 4] += near(low, *frame).min(4.0);
    }
    // Kicks usually mark 1 and 3, so the pair decides before the single beat.
    (0..4)
        .max_by(|a, b| {
            let score = |i: usize| strength[i] + 0.5 * strength[(i + 2) % 4];
            score(*a).total_cmp(&score(*b)).then(b.cmp(a))
        })
        .unwrap()
}

/// How much stronger the attacks are on the beats than anywhere else.
fn confidence(onsets: &[f32], beats: &[usize]) -> f32 {
    let hits = beats.iter().filter(|frame| near(onsets, **frame) > 1.0).count();
    let elsewhere = (0..onsets.len())
        .step_by(7)
        .filter(|frame| near(onsets, *frame) > 1.0)
        .count() as f32
        / onsets.len().div_ceil(7) as f32;
    let hit_rate = hits as f32 / beats.len() as f32;
    ((hit_rate - elsewhere) / (1.0 - elsewhere).max(0.05)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;

    /// Kick on 1 and 3, snare on 2 and 4 and eighth-note hats, over a pad.
    /// `sections` are (beats, bpm); returns the audio and every beat time.
    fn drums(start: f64, sections: &[(usize, f64)]) -> (Vec<f32>, Vec<f64>) {
        let mut beats = vec![start];
        for (count, bpm) in sections {
            for _ in 0..*count {
                beats.push(beats.last().unwrap() + 60.0 / bpm);
            }
        }
        let seconds = beats.last().unwrap() + 0.5;
        let mut audio: Vec<f32> = (0..(seconds * f64::from(RATE)) as usize)
            .map(|i| 0.03 * (TAU * 220.0 * i as f32 / RATE as f32).sin())
            .collect();
        let mut seed = 1u32;
        let mut hit = |at: f64, tone: f32, noise: f32, decay: f32, gain: f32| {
            let first = (at * f64::from(RATE)).round() as usize;
            for i in 0..(RATE / 5) as usize {
                let Some(sample) = audio.get_mut(first + i) else {
                    break;
                };
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let random = (seed >> 16) as f32 / 32_768.0 - 1.0;
                let t = i as f32 / RATE as f32;
                *sample +=
                    gain * (-t / decay).exp() * (tone * (TAU * 60.0 * t).sin() + noise * random);
            }
        };
        for (i, pair) in beats.windows(2).enumerate() {
            if i % 2 == 0 {
                hit(pair[0], 1.0, 0.05, 0.08, if i % 4 == 0 { 0.8 } else { 0.55 });
            } else {
                hit(pair[0], 0.1, 0.6, 0.05, 0.6);
            }
            hit(pair[0], 0.0, 0.3, 0.01, 0.4);
            hit((pair[0] + pair[1]) * 0.5, 0.0, 0.3, 0.01, 0.4);
        }
        (audio, beats)
    }

    fn worst_beat_error(found: &TempoDetection, beats: &[f64]) -> f64 {
        let last = found.beat_count;
        beats
            .iter()
            .map(|time| {
                (0..=last)
                    .map(|i| (found.beat_seconds(i as f64) - time).abs())
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn a_steady_song_gets_one_round_tempo_at_every_sensitivity() {
        for bpm in [82.0, 128.0, 174.0] {
            let (audio, beats) = drums(0.37, &[(96, bpm)]);
            for sensitivity in [
                TempoSensitivity::Constant,
                TempoSensitivity::Low,
                TempoSensitivity::Medium,
                TempoSensitivity::High,
            ] {
                let found = detect_tempo(&audio, RATE, sensitivity, Some(bpm as f32)).unwrap();
                assert_eq!(found.sections.len(), 1, "{bpm} {:?}", found.sections);
                assert_eq!(found.sections[0].bpm, bpm);
                assert!(worst_beat_error(&found, &beats) < 0.008);
                assert!(found.confidence > 0.7, "{}", found.confidence);
            }
        }
    }

    #[test]
    fn sudden_tempo_changes_are_found_on_their_beat() {
        let (audio, beats) = drums(0.5, &[(48, 120.0), (64, 140.0), (40, 96.0)]);
        let found = detect_tempo(&audio, RATE, TempoSensitivity::Medium, None).unwrap();
        let tempos: Vec<_> = found.sections.iter().map(|section| section.bpm).collect();
        assert_eq!(tempos.len(), 3, "{:?}", found.sections);
        for (tempo, expected) in tempos.iter().zip([120.0, 140.0, 96.0]) {
            assert!((tempo - expected).abs() < 0.3, "{:?}", found.sections);
        }
        assert!((found.sections[1].seconds - beats[48]).abs() < 0.03);
        assert!((found.sections[2].seconds - beats[112]).abs() < 0.03);
        assert!(worst_beat_error(&found, &beats) < 0.02);
    }

    #[test]
    fn a_small_tempo_change_is_kept_and_a_gradual_one_is_followed() {
        let (audio, beats) = drums(0.2, &[(80, 120.0), (80, 123.0)]);
        let found = detect_tempo(&audio, RATE, TempoSensitivity::Medium, None).unwrap();
        assert_eq!(found.sections.len(), 2, "{:?}", found.sections);
        assert!(worst_beat_error(&found, &beats) < 0.015);

        let ramp: Vec<_> = (0..100).map(|i| (1, 100.0 + 0.4 * f64::from(i))).collect();
        let (audio, beats) = drums(0.2, &ramp);
        let found = detect_tempo(&audio, RATE, TempoSensitivity::Medium, None).unwrap();
        assert!((3..=16).contains(&found.sections.len()), "{:?}", found.sections);
        assert!(worst_beat_error(&found, &beats) < 0.025);
    }

    #[test]
    fn an_even_intro_joins_the_beat_of_the_drums_without_a_false_tempo_change() {
        let (mut audio, beats) = drums(0.4, &[(96, 120.0)]);
        // Replace the first 32 beats by eighth notes that lean off the beat.
        let end = (beats[32] * f64::from(RATE)) as usize - 200;
        audio[..end].fill(0.0);
        for (i, beat) in beats[..32].iter().enumerate() {
            for (at, gain) in [(*beat, 0.3), ((beat + beats[i + 1]) / 2.0, 0.42)] {
                let first = (at * f64::from(RATE)) as usize;
                for k in 0..(RATE / 5) as usize {
                    let t = k as f32 / RATE as f32;
                    if let Some(sample) = audio[..end].get_mut(first + k) {
                        *sample += gain * (-t / 0.05).exp() * (TAU * 660.0 * t).sin();
                    }
                }
            }
        }
        for sensitivity in [TempoSensitivity::Low, TempoSensitivity::Medium] {
            let found = detect_tempo(&audio, RATE, sensitivity, None).unwrap();
            assert_eq!(found.sections.len(), 1, "{:?}", found.sections);
            assert_eq!(found.sections[0].bpm, 120.0);
            assert!(worst_beat_error(&found, &beats) < 0.02);
        }
    }

    #[test]
    fn the_measure_start_follows_the_kick_and_silence_is_reported() {
        let (audio, beats) = drums(0.4, &[(64, 110.0)]);
        let found = detect_tempo(&audio, RATE, TempoSensitivity::Medium, None).unwrap();
        let downbeat = found.beat_seconds(found.downbeat as f64);
        let nearest = beats
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - downbeat).abs().total_cmp(&(b.1 - downbeat).abs()))
            .unwrap();
        assert_eq!(nearest.0 % 4, 0, "{downbeat}");
        assert!(detect_tempo(&vec![0.0; 220_500], RATE, TempoSensitivity::Medium, None).is_err());
        assert!(detect_tempo(&[0.1; 100], RATE, TempoSensitivity::Medium, None).is_err());
    }
}
