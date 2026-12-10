//! Bounded, score-guided alignment against the selected isolated stem.
//! This estimates a performance clock; uncertain matches remain reviewable.
use editor_core::document::BpmChange;
use editor_formats::musicxml::{MusicXmlScore, ScoreSound};
use editor_timing::converter::TimingEngine;
use std::f32::consts::PI;

const FFT: usize = 8192;
const RATE: f32 = 16_000.0;
const PITCHES: usize = 65;
const FEATURES: usize = 36;

#[derive(Debug, Default)]
pub struct SyncReport {
    pub checked: bool,
    pub adjusted: bool,
    pub needs_review: bool,
    pub original_error: f32,
    pub fitted_error: f32,
    pub message: String,
}

pub struct Alignment {
    pub timing: Option<TimingEngine>,
    pub tempos: Vec<BpmChange>,
    pub offset: f32,
    pub report: SyncReport,
}

impl Alignment {
    fn review(offset: f32, message: impl Into<String>) -> Self {
        Self {
            timing: None,
            tempos: Vec::new(),
            offset,
            report: SyncReport {
                checked: true,
                needs_review: true,
                message: message.into(),
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Complex {
    re: f32,
    im: f32,
}

fn transform(values: &mut [Complex], roots: &[Complex]) {
    let n = values.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            values.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        let half = size / 2;
        let stride = n / size;
        for base in (0..n).step_by(size) {
            for k in 0..half {
                let a = values[base + k];
                let b = values[base + k + half];
                let w = roots[k * stride];
                let re = b.re * w.re - b.im * w.im;
                let im = b.re * w.im + b.im * w.re;
                values[base + k] = Complex {
                    re: a.re + re,
                    im: a.im + im,
                };
                values[base + k + half] = Complex {
                    re: a.re - re,
                    im: a.im - im,
                };
            }
        }
        size *= 2;
    }
}

fn percentile(values: &mut [f32], fraction: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let index = ((values.len() - 1) as f32 * fraction) as usize;
    *values.select_nth_unstable_by(index, f32::total_cmp).1
}

fn normalize(features: &mut [f32; FEATURES]) -> bool {
    let norm = features.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm < 1e-6 {
        return false;
    }
    for value in features {
        *value /= norm;
    }
    true
}

struct Frames {
    pitch: Vec<[f32; FEATURES]>,
    flux: Vec<f32>,
    strength: Vec<f32>,
}

fn audio_frames(samples: &[f32], rate: u32, step: f32) -> Frames {
    let count = (samples.len() as f32 / rate as f32 / step).ceil() as usize + 1;
    let roots: Vec<_> = (0..FFT / 2)
        .map(|i| {
            let angle = -2.0 * PI * i as f32 / FFT as f32;
            Complex {
                re: angle.cos(),
                im: angle.sin(),
            }
        })
        .collect();
    let window: Vec<_> = (0..FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / (FFT - 1) as f32).cos())
        .collect();
    let filters: Vec<Vec<(usize, f32)>> = (28..93)
        .map(|midi| {
            let frequency = 440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0);
            let lo = ((frequency * 2.0_f32.powf(-1.4 / 12.0) * FFT as f32 / RATE).floor() as usize)
                .max(1);
            let hi = ((frequency * 2.0_f32.powf(1.4 / 12.0) * FFT as f32 / RATE).ceil() as usize)
                .min(FFT / 2);
            let mut bins: Vec<_> = (lo..=hi)
                .map(|bin| {
                    let distance = 12.0 * (bin as f32 * RATE / FFT as f32 / frequency).log2();
                    (bin, (-0.5 * (distance / 0.38).powi(2)).exp())
                })
                .collect();
            let sum = bins.iter().map(|(_, w)| w).sum::<f32>().max(1e-6);
            for (_, w) in &mut bins {
                *w /= sum;
            }
            bins
        })
        .collect();
    let mut energy = vec![[0.0; PITCHES]; count];
    let mut levels = vec![0.0; count];
    let mut buffer = vec![Complex::default(); FFT];
    for frame in 0..count {
        let mut power = 0.0;
        for i in 0..FFT {
            let position =
                (frame as f32 * step + (i as f32 - FFT as f32 / 2.0) / RATE) * rate as f32;
            let value = if position >= 0.0 && position < samples.len().saturating_sub(1) as f32 {
                let index = position as usize;
                let fraction = position - index as f32;
                let v = samples[index] * (1.0 - fraction) + samples[index + 1] * fraction;
                if v.is_finite() {
                    v
                } else {
                    0.0
                }
            } else {
                0.0
            };
            power += value * value;
            buffer[i] = Complex {
                re: value * window[i],
                im: 0.0,
            };
        }
        levels[frame] = (power / FFT as f32).sqrt();
        transform(&mut buffer, &roots);
        for (p, bins) in filters.iter().enumerate() {
            energy[frame][p] = bins
                .iter()
                .map(|&(bin, w)| buffer[bin].re.hypot(buffer[bin].im) * w)
                .sum();
        }
    }
    let mut references = [0.0_f32; PITCHES];
    for p in 0..PITCHES {
        let mut values: Vec<_> = energy.iter().map(|e| e[p]).collect();
        references[p] = percentile(&mut values, 0.85);
    }
    // Do not normalize nearly empty frequency bands up to the same level as
    // real notes: spectral leakage in a sustained tone is not another melody.
    let floor = references.iter().copied().fold(0.0_f32, f32::max) * 0.02;
    let frame_floors: Vec<_> = energy
        .iter()
        .map(|frame| frame.iter().copied().fold(0.0_f32, f32::max) * 0.02)
        .collect();
    for p in 0..PITCHES {
        let scale = references[p].max(floor).max(0.03);
        for (i, e) in energy.iter_mut().enumerate() {
            e[p] = (3.0 * (e[p] - frame_floors[i]).max(0.0) / scale).ln_1p();
        }
    }
    let mut level_order = levels.clone();
    let reference = percentile(&mut level_order, 0.70).max(1e-6);
    let strength: Vec<_> = levels
        .iter()
        .map(|v| (v / reference).clamp(0.0, 1.0))
        .collect();
    let mut flux = vec![0.0_f32; count];
    for i in 1..count {
        flux[i] = (0..PITCHES)
            .map(|p| (energy[i][p] - energy[i - 1][p]).max(0.0))
            .sum();
    }
    let raw_flux = flux.clone();
    let radius = (2.5 / step).round() as usize;
    let mut prefix = vec![0.0; count + 1];
    for i in 0..count {
        prefix[i + 1] = prefix[i] + raw_flux[i];
    }
    for i in 0..count {
        let a = i.saturating_sub(radius);
        let b = (i + radius + 1).min(count);
        let mean = (prefix[b] - prefix[a]) / (b - a) as f32;
        flux[i] = (raw_flux[i] / (2.0 * mean).max(0.1)).clamp(0.0, 1.5) / 1.5;
    }
    let mut pitch = vec![[0.0; FEATURES]; count];
    for i in 0..count {
        for (p, &val) in energy[i].iter().enumerate().take(PITCHES) {
            let midi = p + 28;
            let pc = midi % 12;
            pitch[i][pc] += val;
            pitch[i][12 + pc] += val * if midi < 58 { 1.0 } else { 0.15 };
            pitch[i][24 + pc] += val * if midi >= 58 { 1.0 } else { 0.15 };
        }
        for base in [0, 12, 24] {
            let mut values = pitch[i][base..base + 12].to_vec();
            let floor = percentile(&mut values, 0.30);
            for slot in pitch[i].iter_mut().skip(base).take(12) {
                *slot = (*slot - floor).max(0.0);
            }
        }
        if strength[i] < 0.025 {
            pitch[i] = [0.0; FEATURES];
        } else {
            normalize(&mut pitch[i]);
        }
    }
    Frames {
        pitch,
        flux,
        strength,
    }
}

fn score_frames(score: &MusicXmlScore, timing: &TimingEngine, step: f32) -> Frames {
    let count = (timing.tick_to_seconds(score.end_tick) / step).ceil() as usize + 1;
    let mut pitch = vec![[0.0; FEATURES]; count];
    let mut attack = vec![false; count];
    for note in &score.notes {
        let ScoreSound::Pitch(midi) = note.sound else {
            continue;
        };
        let a = (timing.tick_to_seconds(note.start) / step).round().max(0.0) as usize;
        let b = ((timing.tick_to_seconds(note.end) / step).round() as usize)
            .max(a + 1)
            .min(count);
        if a >= count {
            continue;
        }
        attack[a] = true;
        for (i, values) in pitch.iter_mut().enumerate().take(b).skip(a) {
            let weight = (-0.3 * (i - a) as f32 * step).exp();
            let pc = usize::from(midi % 12);
            values[pc] += weight;
            values[12 + pc] += weight * if midi < 58 { 1.0 } else { 0.15 };
            values[24 + pc] += weight * if midi >= 58 { 1.0 } else { 0.15 };
        }
    }
    let strength: Vec<_> = pitch
        .iter_mut()
        .map(|p| if normalize(p) { 1.0 } else { 0.0 })
        .collect();
    let mut flux = vec![0.0_f32; count];
    let radius = (0.3 / step).ceil() as usize;
    for (i, &is_attack) in attack.iter().enumerate() {
        if is_attack {
            for (j, value) in flux
                .iter_mut()
                .enumerate()
                .take((i + radius + 1).min(count))
                .skip(i.saturating_sub(radius))
            {
                let distance = i.abs_diff(j) as f32 * step;
                *value = (*value).max((-0.5 * (distance / 0.075).powi(2)).exp());
            }
        }
    }
    Frames {
        pitch,
        flux,
        strength,
    }
}

fn pitch_cost(a: &[f32; FEATURES], b: &[f32; FEATURES]) -> f32 {
    (1.0 - a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>()).clamp(0.0, 1.0)
}

fn local_cost(a: &Frames, b: &Frames, i: usize, j: usize) -> f32 {
    let cost = if a.strength[i] == 0.0 {
        0.12 + 0.7 * b.strength[j]
    } else {
        pitch_cost(&a.pitch[i], &b.pitch[j])
    };
    cost + if b.strength[j] < 0.025 { 0.1 } else { 0.0 } + 0.65 * (a.flux[i] - b.flux[j]).abs()
}

fn align_frames(a: &Frames, b: &Frames, step: f32) -> Option<Vec<f32>> {
    let (n, m) = (a.pitch.len(), b.pitch.len());
    let mut trace = vec![0_u8; n.checked_mul(m)?];
    let mut rows = vec![vec![f32::INFINITY; m + 1]; 4];
    rows[0][0] = 0.0;
    let band = (90.0 / step).ceil() as usize;
    for i in 1..=n {
        rows[i % 4].fill(f32::INFINITY);
        let center = i * m / n;
        for j in center.saturating_sub(band).max(1)..=(center + band).min(m) {
            let cost = local_cost(a, b, i - 1, j - 1);
            let mut best = rows[(i - 1) % 4][j - 1] + 2.0 * cost;
            let mut choice = 1;
            let choices = [
                (1, 2, 2, 0.08),
                (2, 1, 3, 0.08),
                (1, 3, 4, 0.25),
                (3, 1, 5, 0.25),
            ];
            for (di, dj, code, penalty) in choices {
                if i < di || j < dj {
                    continue;
                }
                let extra = if di == 1 {
                    (1..dj)
                        .map(|k| local_cost(a, b, i - 1, j - 1 - k))
                        .sum::<f32>()
                } else {
                    (1..di)
                        .map(|k| local_cost(a, b, i - 1 - k, j - 1))
                        .sum::<f32>()
                };
                let candidate = rows[(i - di) % 4][j - dj] + extra + 2.0 * cost + penalty;
                if candidate < best {
                    best = candidate;
                    choice = code;
                }
            }
            rows[i % 4][j] = best;
            trace[(i - 1) * m + j - 1] = choice;
        }
    }
    if !rows[n % 4][m].is_finite() {
        return None;
    }
    let (mut i, mut j) = (n - 1, m - 1);
    let mut map = vec![f32::NAN; n];
    loop {
        map[i] = j as f32 * step;
        let (di, dj) = match trace[i * m + j] {
            1 => (1, 1),
            2 => (1, 2),
            3 => (2, 1),
            4 => (1, 3),
            5 => (3, 1),
            _ => return None,
        };
        if i < di || j < dj {
            break;
        }
        i -= di;
        j -= dj;
    }
    let known: Vec<_> = map
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.is_finite().then_some((i, *v)))
        .collect();
    if known.len() < 2 {
        return None;
    }
    for &(i, value) in &known {
        map[i] = value;
    }
    for pair in known.windows(2) {
        let ((a, va), (b, vb)) = (pair[0], pair[1]);
        for (i, value) in map.iter_mut().enumerate().take(b).skip(a + 1) {
            *value = va + (vb - va) * (i - a) as f32 / (b - a) as f32;
        }
    }
    map[..known[0].0].fill(known[0].1);
    map[known.last()?.0..].fill(known.last()?.1);
    Some(map)
}

fn interpolate(values: &[f32], frame: f32) -> f32 {
    let frame = frame.clamp(0.0, values.len().saturating_sub(1) as f32);
    let a = frame as usize;
    let b = (a + 1).min(values.len() - 1);
    values[a] + (values[b] - values[a]) * (frame - a as f32)
}

fn smooth_clock(observed: &[f64], weights: &[f64]) -> Vec<f64> {
    let n = observed.len();
    let mut result = observed.to_vec();
    for _ in 0..10 {
        let mut diagonal = weights.to_vec();
        let mut first = vec![0.0; n];
        let mut second = vec![0.0; n];
        for i in 0..n.saturating_sub(2) {
            let curvature = result[i] - 2.0 * result[i + 1] + result[i + 2];
            let lambda = 3.0 / (curvature * curvature + 0.012_f64.powi(2)).sqrt();
            diagonal[i] += lambda;
            diagonal[i + 1] += 4.0 * lambda;
            diagonal[i + 2] += lambda;
            first[i + 1] -= 2.0 * lambda;
            first[i + 2] -= 2.0 * lambda;
            second[i + 2] += lambda;
        }
        let mut l0 = vec![0.0; n];
        let mut l1 = vec![0.0; n];
        let mut l2 = vec![0.0; n];
        let mut rhs = vec![0.0; n];
        for i in 0..n {
            if i >= 2 {
                l2[i] = second[i] / l0[i - 2];
            }
            if i >= 1 {
                l1[i] = (first[i] - if i >= 2 { l2[i] * l1[i - 1] } else { 0.0 }) / l0[i - 1];
            }
            l0[i] = (diagonal[i] - l1[i] * l1[i] - l2[i] * l2[i])
                .max(1e-12)
                .sqrt();
            rhs[i] = (weights[i] * observed[i]
                - if i >= 1 { l1[i] * rhs[i - 1] } else { 0.0 }
                - if i >= 2 { l2[i] * rhs[i - 2] } else { 0.0 })
                / l0[i];
        }
        for i in (0..n).rev() {
            result[i] = (rhs[i]
                - if i + 1 < n {
                    l1[i + 1] * result[i + 1]
                } else {
                    0.0
                }
                - if i + 2 < n {
                    l2[i + 2] * result[i + 2]
                } else {
                    0.0
                })
                / l0[i];
        }
    }
    result
}

fn measure_boundaries(score: &MusicXmlScore, resolution: u32) -> Vec<i64> {
    let mut tick = 0;
    let mut result = vec![0];
    while tick < score.end_tick {
        let meter = score.meters.iter().rev().find(|m| m.tick <= tick);
        let length = meter
            .map(|m| {
                (i64::from(resolution) * i64::from(m.numerator) * 4)
                    / (1_i64 << m.denominator_power.min(8))
            })
            .unwrap_or(i64::from(resolution) * 4)
            .max(1);
        let next_change = score
            .meters
            .iter()
            .find(|m| m.tick > tick)
            .map(|m| m.tick)
            .unwrap_or(score.end_tick);
        tick = (tick + length).min(next_change).min(score.end_tick);
        result.push(tick);
    }
    result
}

// A transcription can contain notes from spill while the selected instrument
// is silent. Unrestricted DTW then stretches those notes onto unrelated music.
// First try a slowly varying local lag: silent windows carry no timing evidence,
// and neighboring audible phrases establish the clock across them.
#[allow(clippy::too_many_arguments)]
fn local_performance_clock(
    score: &MusicXmlScore,
    timing: &TimingEngine,
    symbolic: &Frames,
    audio: &Frames,
    step: f32,
    resolution: u32,
    offset: f32,
    crop: f32,
) -> Option<Alignment> {
    let hop = (8.0 / step).round().max(1.0) as usize;
    let radius = (8.0 / step).round().max(1.0) as usize;
    let lag = (6.0 / step).round() as isize;
    let width = (2 * lag + 1) as usize;
    let centers: Vec<_> = (0..symbolic.pitch.len()).step_by(hop).collect();
    let mut costs = vec![vec![0.0_f32; width]; centers.len()];
    for (window, &center) in centers.iter().enumerate() {
        let first = center.saturating_sub(radius);
        let last = (center + radius + 1).min(symbolic.pitch.len());
        for (column, cost) in costs[window].iter_mut().enumerate() {
            let shift = column as isize - lag;
            let (mut sum, mut count) = (0.0, 0);
            for i in (first..last).step_by(2) {
                if symbolic.strength[i] == 0.0 {
                    continue;
                }
                let j = i as isize + shift;
                sum += if j < 0 || j as usize >= audio.pitch.len() {
                    0.60
                } else if audio.strength[j as usize] < 0.04 {
                    // Do not seek a different phrase merely to escape silence.
                    0.60
                } else {
                    pitch_cost(&symbolic.pitch[i], &audio.pitch[j as usize])
                };
                count += 1;
            }
            *cost = if count == 0 { 0.60 } else { sum / count as f32 };
        }
    }
    let mut previous: Vec<_> = costs[0]
        .iter()
        .enumerate()
        .map(|(j, cost)| cost + 0.025 * ((j as isize - lag) as f32 * step).powi(2))
        .collect();
    let mut trace = vec![vec![0_usize; width]; centers.len()];
    let max_change = (0.48 / step).ceil() as usize;
    for window in 1..centers.len() {
        let mut next = vec![f32::INFINITY; width];
        for j in 0..width {
            let start = j.saturating_sub(max_change);
            let end = (j + max_change).min(width - 1);
            for (k, &prev_cost) in previous.iter().enumerate().take(end + 1).skip(start) {
                let movement = (j as f32 - k as f32) * step;
                let candidate = prev_cost + costs[window][j] + 0.35 * movement.powi(2);
                if candidate < next[j] {
                    next[j] = candidate;
                    trace[window][j] = k;
                }
            }
        }
        previous = next;
    }
    let mut column = (0..width).min_by(|&a, &b| previous[a].total_cmp(&previous[b]))?;
    let mut lags = vec![0.0; centers.len()];
    for window in (0..centers.len()).rev() {
        lags[window] = (column as isize - lag) as f32 * step;
        column = trace[window][column];
    }
    let beats = (score.end_tick as f64 / f64::from(resolution)).ceil() as usize + 1;
    if beats > 8192 {
        return None;
    }
    let observed: Vec<_> = (0..beats)
        .map(|beat| {
            let seconds = timing.tick_to_seconds(beat as i64 * i64::from(resolution));
            f64::from(seconds + crop + interpolate(&lags, seconds / (hop as f32 * step)))
        })
        .collect();
    let clock: Vec<_> = smooth_clock(&observed, &vec![1.0; beats])
        .into_iter()
        .map(|v| v as f32)
        .collect();
    let fitted_offset = clock[0];
    let boundaries = measure_boundaries(score, resolution);
    let mut tempos: Vec<BpmChange> = Vec::new();
    for pair in boundaries.windows(2) {
        let a = interpolate(&clock, pair[0] as f32 / resolution as f32);
        let b = interpolate(&clock, pair[1] as f32 / resolution as f32);
        let bpm = (pair[1] - pair[0]) as f32 / resolution as f32 * 60.0 / (b - a);
        if !bpm.is_finite() || !(40.0..=240.0).contains(&bpm) {
            return None;
        }
        if tempos.last().is_none_or(|p| (p.bpm - bpm).abs() > 0.02) {
            tempos.push(BpmChange { tick: pair[0], bpm });
        }
    }
    let fitted = TimingEngine::new(resolution, fitted_offset, &tempos);
    let (mut original_error, mut fitted_error, mut good, mut supported, mut count) =
        (0.0, 0.0, 0, 0, 0);
    for i in (0..symbolic.pitch.len()).step_by(2) {
        if symbolic.strength[i] == 0.0 {
            continue;
        }
        let source = i as f32 * step;
        let adjusted = fitted.tick_to_seconds(timing.seconds_to_tick(source));
        let before = ((source + offset - crop) / step).round() as isize;
        let after = ((adjusted - crop) / step).round() as isize;
        let cost = |frame: isize| {
            if frame < 0
                || frame as usize >= audio.pitch.len()
                || audio.strength[frame as usize] < 0.04
            {
                0.60
            } else {
                pitch_cost(&symbolic.pitch[i], &audio.pitch[frame as usize])
            }
        };
        original_error += cost(before);
        fitted_error += cost(after);
        if after >= 0
            && (after as usize) < audio.pitch.len()
            && audio.strength[after as usize] >= 0.04
        {
            supported += 1;
            if cost(after) < 0.53 {
                good += 1;
            }
        }
        count += 1;
    }
    if count == 0 || supported < 12 {
        return None;
    }
    original_error /= count as f32;
    fitted_error /= count as f32;
    let reliable = supported as f32 / count as f32 >= 0.50
        && good as f32 / supported as f32 >= 0.70
        && fitted_error < 0.49;
    let changed = fitted_error < original_error * 0.90 && original_error - fitted_error > 0.045;
    if !reliable || !changed {
        return None;
    }
    Some(Alignment {
        timing: Some(fitted),
        tempos,
        offset: fitted_offset,
        report: SyncReport {
            checked: true,
            adjusted: true,
            needs_review: false,
            original_error,
            fitted_error,
            message: "Inicio y tempo ajustados por frases audibles del stem. Los silencios no se usan para desplazar la partitura; revisa el borrador antes de aplicar.".into(),
        },
    })
}

// Percussion has no chroma. Verify its transient pattern against each candidate
// clock instead of sending it through pitch DTW or silently skipping the check.
// Repeated drum grooves cannot establish a new absolute tempo map reliably on
// their own; an incompatible clock requires review rather than a speculative fit.
fn percussion_onsets(samples: &[f32], rate: u32) -> Vec<f32> {
    const SIZE: usize = 1024;
    const STEP: f32 = 0.02;
    let count = (samples.len() as f32 / rate as f32 / STEP).ceil() as usize + 1;
    let roots: Vec<_> = (0..SIZE / 2)
        .map(|i| {
            let angle = -2.0 * PI * i as f32 / SIZE as f32;
            Complex {
                re: angle.cos(),
                im: angle.sin(),
            }
        })
        .collect();
    let mut buffer = vec![Complex::default(); SIZE];
    let mut energy = vec![[0.0_f32; 3]; count];
    for (frame, bands) in energy.iter_mut().enumerate() {
        for (i, value) in buffer.iter_mut().enumerate() {
            let position =
                (frame as f32 * STEP + (i as f32 - SIZE as f32 / 2.0) / RATE) * rate as f32;
            let sample = if position >= 0.0 && position < samples.len().saturating_sub(1) as f32 {
                let index = position as usize;
                let fraction = position - index as f32;
                samples[index] * (1.0 - fraction) + samples[index + 1] * fraction
            } else {
                0.0
            };
            value.re = if sample.is_finite() {
                sample * (0.5 - 0.5 * (2.0 * PI * i as f32 / (SIZE - 1) as f32).cos())
            } else {
                0.0
            };
            value.im = 0.0;
        }
        transform(&mut buffer, &roots);
        for (band, (low, high)) in [(30.0, 180.0), (180.0, 2200.0), (2200.0, 7800.0)]
            .into_iter()
            .enumerate()
        {
            let a = (low * SIZE as f32 / RATE).ceil() as usize;
            let b = (high * SIZE as f32 / RATE).ceil() as usize;
            bands[band] = (buffer[a..b]
                .iter()
                .map(|v| v.re * v.re + v.im * v.im)
                .sum::<f32>()
                / (b - a) as f32)
                .sqrt();
        }
    }
    for band in 0..3 {
        let mut levels: Vec<_> = energy.iter().map(|e| e[band]).collect();
        let reference = percentile(&mut levels, 0.85).max(0.03);
        for frame in &mut energy {
            frame[band] = (3.0 * frame[band] / reference).ln_1p();
        }
    }
    let mut flux = vec![0.0_f32; count];
    let mut prefix = vec![0.0; count + 1];
    for i in 1..count {
        flux[i] = (0..3)
            .map(|b| (energy[i][b] - energy[i - 1][b]).max(0.0))
            .sum();
    }
    for i in 0..count {
        prefix[i + 1] = prefix[i] + flux[i];
    }
    let normalized: Vec<_> = (0..count)
        .map(|i| {
            let a = i.saturating_sub(75);
            let b = (i + 76).min(count);
            flux[i] / (3.0 * (prefix[b] - prefix[a]) / (b - a) as f32).max(0.1)
        })
        .collect();
    (1..count.saturating_sub(1))
        .filter(|&i| {
            normalized[i] > 1.0
                && normalized[i] >= normalized[i - 1]
                && normalized[i] > normalized[i + 1]
        })
        .map(|i| i as f32 * STEP)
        .collect()
}

fn percussion_match(score: &MusicXmlScore, timing: &TimingEngine, onsets: &[f32]) -> (f32, bool) {
    if onsets.len() < 12 {
        return (0.0, false);
    }
    let attacks: std::collections::BTreeSet<_> = score.notes.iter().map(|n| n.start).collect();
    let times: Vec<_> = attacks
        .into_iter()
        .map(|tick| timing.tick_to_seconds(tick))
        .collect();
    if times.len() < 12 {
        return (0.0, false);
    }
    let matched = |time: f32| {
        let i = onsets.partition_point(|&at| at < time);
        let distance = onsets
            .get(i)
            .map(|at| (at - time).abs())
            .unwrap_or(f32::INFINITY)
            .min(
                i.checked_sub(1)
                    .map(|j| (onsets[j] - time).abs())
                    .unwrap_or(f32::INFINITY),
            );
        distance <= 0.085
    };
    let coverage = times.iter().filter(|&&time| matched(time)).count() as f32 / times.len() as f32;
    // A dense or unrelated stem can hit many arbitrary times. Require the score
    // to outperform displaced control patterns, and check the entire song.
    let control = [-0.31, -0.20, -0.12, 0.12, 0.20, 0.31]
        .iter()
        .map(|shift| {
            times.iter().filter(|&&time| matched(time + shift)).count() as f32 / times.len() as f32
        })
        .sum::<f32>()
        / 6.0;
    let sections_ok = times.chunks(times.len().div_ceil(3)).all(|section| {
        section.iter().filter(|&&time| matched(time)).count() as f32 / section.len() as f32 >= 0.55
    });
    #[cfg(test)]
    eprintln!("Percussion coverage={coverage:.3}, control={control:.3}, sections_ok={sections_ok}");
    (
        coverage,
        coverage >= 0.70 && coverage - control >= 0.15 && sections_ok,
    )
}

fn estimate_percussion(
    score: &MusicXmlScore,
    samples: &[f32],
    rate: u32,
    resolution: u32,
    offset: f32,
    reference: Option<(f32, &[BpmChange])>,
) -> Alignment {
    let onsets = percussion_onsets(samples, rate);
    let (original, original_ok) = percussion_match(
        score,
        &TimingEngine::new(resolution, offset, &score.tempos),
        &onsets,
    );
    if let Some((project_offset, tempos)) = reference {
        let timing = TimingEngine::new(resolution, project_offset, tempos);
        let (coverage, reliable) = percussion_match(score, &timing, &onsets);
        if reliable && coverage > original + 0.10 {
            return Alignment {
                timing: Some(timing), tempos: tempos.to_vec(), offset: project_offset,
                report: SyncReport { checked: true, adjusted: true, needs_review: false,
                    original_error: 1.0 - original, fitted_error: 1.0 - coverage,
                    message: "Los golpes de batería coinciden con el reloj del proyecto. Se usa ese reloj para conservar los cambios de tempo; escucha el borrador antes de aplicar.".into() },
            };
        }
    }
    Alignment {
        timing: None,
        tempos: Vec::new(),
        offset,
        report: SyncReport {
            checked: true,
            adjusted: false,
            needs_review: !original_ok,
            original_error: 1.0 - original,
            fitted_error: 1.0 - original,
            message: if original_ok {
                "Los ataques de la batería son compatibles con los tiempos escritos. Escucha el borrador antes de aplicar.".into()
            } else {
                "Los golpes de batería no coinciden de forma fiable con el stem. Un desplazamiento fijo puede ocultar cambios de tempo; los patrones repetidos no permiten estimarlos con seguridad. Ajusta el reloj del proyecto o usa una pista melódica como referencia y vuelve a analizar.".into()
            },
        },
    }
}

#[cfg(test)]
pub fn estimate(
    score: &MusicXmlScore,
    samples: &[f32],
    rate: u32,
    resolution: u32,
    offset: f32,
) -> Alignment {
    estimate_with_reference(score, samples, rate, resolution, offset, None)
}

pub fn estimate_with_reference(
    score: &MusicXmlScore,
    samples: &[f32],
    rate: u32,
    resolution: u32,
    offset: f32,
    reference: Option<(f32, &[BpmChange])>,
) -> Alignment {
    let pitched = score
        .notes
        .iter()
        .filter(|n| matches!(n.sound, ScoreSound::Pitch(_)))
        .count();
    let timing = TimingEngine::new(resolution, 0.0, &score.tempos);
    let score_duration = timing.tick_to_seconds(score.end_tick);
    let audio_duration = samples.len() as f32 / rate.max(1) as f32;
    if rate == 0
        || resolution == 0
        || score_duration > 900.0
        || audio_duration > 900.0
        || !offset.is_finite()
    {
        return Alignment::review(offset, "No se pudo verificar automáticamente la sincronización de este archivo. Revisa el tempo y el desfase.");
    }
    if score.notes.len() < 12 || audio_duration < 5.0 || score_duration < 5.0 {
        return Alignment::review(offset, "No hay suficientes ataques o duración para comprobar la sincronización. Revisa los tiempos antes de aplicar.");
    }
    if score.notes.len() - pitched > pitched {
        return estimate_percussion(score, samples, rate, resolution, offset, reference);
    }
    if pitched < 12 {
        return Alignment::review(
            offset,
            "No hay suficientes notas con altura para comprobar la sincronización.",
        );
    }
    let step = (score_duration.max(audio_duration) / 4500.0).max(0.10);
    // A user-authored pickup offset constrains where score time zero begins.
    // Do not force the written leading rests to align with audio before that point.
    let crop_samples = ((offset.max(0.0) * rate as f32).floor() as usize).min(samples.len());
    if crop_samples >= samples.len() {
        return Alignment::review(
            offset,
            "El desfase deja la partitura fuera del stem. Revisa el punto de inicio.",
        );
    }
    let crop = crop_samples as f32 / rate as f32;
    let audio = audio_frames(&samples[crop_samples..], rate, step);
    let symbolic = score_frames(score, &timing, step);
    if audio.strength.iter().filter(|&&v| v > 0.025).count() < 12 {
        return Alignment::review(
            offset,
            "El stem está vacío o no aporta señal suficiente para comprobar la sincronización.",
        );
    }
    if let Some(alignment) = local_performance_clock(
        score, &timing, &symbolic, &audio, step, resolution, offset, crop,
    ) {
        return alignment;
    }
    let Some(map) = align_frames(&symbolic, &audio, step) else {
        return Alignment::review(offset, "La partitura y el stem no tienen una alineación continua fiable. Comprueba que sean la misma versión.");
    };
    let beats = (score.end_tick as f64 / f64::from(resolution)).ceil() as usize + 1;
    if beats > 8192 {
        return Alignment::review(
            offset,
            "La partitura tiene demasiados pulsos para ajustar el tempo automáticamente.",
        );
    }
    let attacks: std::collections::BTreeSet<_> = score.notes.iter().map(|n| n.start).collect();
    let observed: Vec<_> = (0..beats)
        .map(|beat| {
            f64::from(
                crop + interpolate(
                    &map,
                    timing.tick_to_seconds(beat as i64 * i64::from(resolution)) / step,
                ),
            )
        })
        .collect();
    let mut weights: Vec<_> = (0..beats)
        .map(|beat| {
            if attacks.contains(&(beat as i64 * i64::from(resolution))) {
                1.0
            } else {
                0.08
            }
        })
        .collect();
    let mut observed = observed;
    observed[0] = f64::from(offset);
    weights[0] = 100.0;
    let fitted = smooth_clock(&observed, &weights);
    let clock: Vec<_> = fitted
        .iter()
        .map(|v| (*v - fitted[0] + f64::from(offset)) as f32)
        .collect();
    let boundaries = measure_boundaries(score, resolution);
    let mut tempos = Vec::new();
    for pair in boundaries.windows(2) {
        let start = interpolate(&clock, pair[0] as f32 / resolution as f32);
        let end = interpolate(&clock, pair[1] as f32 / resolution as f32);
        let bpm = (pair[1] - pair[0]) as f32 / resolution as f32 * 60.0 / (end - start);
        if !bpm.is_finite() || !(40.0..=240.0).contains(&bpm) {
            return Alignment::review(offset, "La coincidencia exige cambios de tempo poco fiables. Comprueba el stem y la versión de la partitura.");
        }
        if tempos
            .last()
            .is_none_or(|previous: &BpmChange| (previous.bpm - bpm).abs() > 0.02)
        {
            tempos.push(BpmChange { tick: pair[0], bpm });
        }
    }
    let fitted_timing = TimingEngine::new(resolution, offset, &tempos);
    let (mut original_error, mut fitted_error, mut good, mut count) = (0.0, 0.0, 0, 0);
    let mut shifts = Vec::new();
    for i in 0..symbolic.pitch.len() {
        if symbolic.strength[i] == 0.0 {
            continue;
        }
        let source_seconds = i as f32 * step;
        let tick = timing.seconds_to_tick(source_seconds);
        let fitted_seconds = fitted_timing.tick_to_seconds(tick);
        let original = ((source_seconds + offset - crop) / step).round().max(0.0) as usize;
        let adjusted = ((fitted_seconds - crop) / step).round().max(0.0) as usize;
        let a = pitch_cost(
            &symbolic.pitch[i],
            &audio.pitch[original.min(audio.pitch.len() - 1)],
        );
        let b = pitch_cost(
            &symbolic.pitch[i],
            &audio.pitch[adjusted.min(audio.pitch.len() - 1)],
        );
        original_error += a;
        fitted_error += b;
        count += 1;
        if b < 0.50 {
            good += 1;
        }
        shifts.push((fitted_seconds - source_seconds - offset).abs());
    }
    if count == 0 {
        return Alignment::review(
            offset,
            "No hay notas con altura suficiente para comprobar el tempo.",
        );
    }
    original_error /= count as f32;
    fitted_error /= count as f32;
    let reliable = fitted_error < 0.53 && good as f32 / count as f32 >= 0.60;
    let changed = reliable
        && fitted_error < original_error * 0.86
        && original_error - fitted_error > 0.06
        && percentile(&mut shifts, 0.5) > 0.12;
    // Saturated guitar stems have stronger harmonics than isolated piano.
    // Keep a compatible existing clock unless the fit improves it substantially.
    let baseline_ok = original_error < 0.58;
    let report = SyncReport {
        checked: true,
        adjusted: changed,
        needs_review: !changed && !baseline_ok,
        original_error,
        fitted_error,
        message: if changed {
            "Tempo variable estimado a partir del stem. Escucha varios tramos del borrador antes de aplicar.".into()
        } else if baseline_ok {
            "Los tiempos de la partitura son compatibles con el stem; se conservan.".into()
        } else {
            "La partitura no coincide de forma fiable con el stem. Revisa el tempo, el desfase y la versión del audio antes de aplicar.".into()
        },
    };
    Alignment {
        timing: changed.then_some(fitted_timing),
        tempos: if changed { tempos } else { Vec::new() },
        offset,
        report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drums_verify_transients_and_reuse_a_matching_project_clock() {
        let mut score = melody_score(&[60; 24]);
        for note in &mut score.notes {
            note.sound = ScoreSound::Drum(editor_formats::musicxml::DrumSound::Snare);
        }
        let rate = 8_000_u32;
        let samples: Vec<_> = (0..rate * 19)
            .map(|i| {
                let phase = (i as f32 / rate as f32) % 0.75;
                0.4 * (-65.0 * phase).exp() * (2.0 * PI * 550.0 * i as f32 / rate as f32).sin()
            })
            .collect();
        let incompatible = estimate(&score, &samples, rate, 192, 0.0);
        assert!(
            incompatible.report.checked
                && incompatible.report.needs_review
                && incompatible.timing.is_none(),
            "{:?}",
            incompatible.report
        );
        let tempos = vec![BpmChange { tick: 0, bpm: 80.0 }];
        let matching =
            estimate_with_reference(&score, &samples, rate, 192, 0.0, Some((0.0, &tempos)));
        assert!(
            matching.report.checked && matching.report.adjusted && !matching.report.needs_review,
            "{:?}",
            matching.report
        );
        assert_eq!(matching.tempos[0].bpm, 80.0);
        score.tempos = tempos;
        let correct = estimate(&score, &samples, rate, 192, 0.0);
        assert!(
            correct.report.checked && !correct.report.needs_review && correct.timing.is_none(),
            "{:?}",
            correct.report
        );
        let silent = estimate(&score, &vec![0.0; samples.len()], rate, 192, 0.0);
        assert!(silent.report.checked && silent.report.needs_review && silent.timing.is_none());
    }

    #[test]
    fn short_scores_are_reported_as_unverified_instead_of_silently_passing() {
        let result = estimate(&melody_score(&[60]), &[0.0; 800], 8_000, 192, 0.0);
        assert!(result.report.checked && result.report.needs_review);
    }

    #[test]
    fn silent_stem_cannot_be_reported_as_a_reliable_match() {
        let score = MusicXmlScore {
            part_name: "Piano".into(),
            notes: (0..16)
                .map(|i| editor_formats::musicxml::ScoreNote {
                    start: i * 192,
                    end: (i + 1) * 192,
                    measure: i as usize / 4 + 1,
                    sound: ScoreSound::Pitch(60 + (i % 7) as u8),
                    staff: Some(1),
                })
                .collect(),
            tempos: vec![BpmChange {
                tick: 0,
                bpm: 120.0,
            }],
            meters: Vec::new(),
            end_tick: 3072,
        };
        let result = estimate(&score, &vec![0.0; 8_000 * 9], 8_000, 192, 0.0);
        assert!(result.report.needs_review && result.timing.is_none());
    }

    #[test]
    fn missing_transcribed_phrases_do_not_pull_the_clock_away_from_audible_notes() {
        let pitches: Vec<_> = (0..96)
            .map(|i| [60, 67, 64, 72, 62, 69, 65, 71, 74, 63, 68][(i * 7 + i / 9) % 11])
            .collect();
        let score = melody_score(&pitches);
        let rate = 8_000_u32;
        let mut samples = vec![0.0; rate as usize * 51];
        for (i, &midi) in pitches.iter().enumerate() {
            // The score includes attacks during two absent instrument phrases.
            if (24..36).contains(&i) || (58..68).contains(&i) {
                continue;
            }
            let start = 0.5 + i as f32 * 0.51;
            let frequency = 440.0 * 2.0_f32.powf((f32::from(midi) - 69.0) / 12.0);
            let first = (start * rate as f32) as usize;
            let length = (0.40 * rate as f32) as usize;
            for n in 0..length {
                let t = n as f32 / rate as f32;
                samples[first + n] = 0.25 * (-3.0 * t).exp() * (2.0 * PI * frequency * t).sin();
            }
        }
        let alignment = estimate(&score, &samples, rate, 192, 0.0);
        assert!(
            alignment.report.adjusted && !alignment.report.needs_review,
            "{:?}",
            alignment.report
        );
        let clock = alignment.timing.unwrap();
        for beat in [4, 20, 44, 80, 92] {
            assert!(
                (clock.tick_to_seconds(beat * 192) - (0.5 + beat as f32 * 0.51)).abs() < 0.16,
                "beat={beat}, time={}",
                clock.tick_to_seconds(beat * 192)
            );
        }
    }

    fn melody_score(pitches: &[u8]) -> MusicXmlScore {
        MusicXmlScore {
            part_name: "Piano".into(),
            notes: pitches
                .iter()
                .enumerate()
                .map(|(i, &midi)| editor_formats::musicxml::ScoreNote {
                    start: i as i64 * 192,
                    end: i as i64 * 192 + 180,
                    measure: i / 4 + 1,
                    sound: ScoreSound::Pitch(midi),
                    staff: Some(1),
                })
                .collect(),
            tempos: vec![BpmChange {
                tick: 0,
                bpm: 120.0,
            }],
            meters: Vec::new(),
            end_tick: pitches.len() as i64 * 192,
        }
    }

    #[test]
    fn unrelated_audio_is_not_accepted_and_correctly_aligned_audio_is_kept() {
        let rate = 8_000;
        let samples: Vec<_> = (0..rate * 9)
            .map(|i| {
                let phase = (i % (rate / 2)) as f32 / rate as f32;
                0.2 * (-3.0 * phase).exp() * (2.0 * PI * 440.0 * i as f32 / rate as f32).sin()
            })
            .collect();
        let wrong = estimate(
            &melody_score(&[
                48, 50, 51, 53, 55, 56, 58, 60, 62, 63, 65, 67, 68, 70, 72, 74,
            ]),
            &samples,
            rate as u32,
            192,
            0.0,
        );
        assert!(
            wrong.report.needs_review && wrong.timing.is_none(),
            "{:?}",
            wrong.report
        );
        let correct = estimate(&melody_score(&[69; 16]), &samples, rate as u32, 192, 0.0);
        assert!(
            !correct.report.needs_review && correct.timing.is_none(),
            "{:?}",
            correct.report
        );
    }

    #[test]
    fn fft_finds_the_written_tone() {
        let roots: Vec<_> = (0..FFT / 2)
            .map(|i| {
                let a = -2.0 * PI * i as f32 / FFT as f32;
                Complex {
                    re: a.cos(),
                    im: a.sin(),
                }
            })
            .collect();
        let bin = 225;
        let mut signal: Vec<_> = (0..FFT)
            .map(|i| Complex {
                re: (2.0 * PI * bin as f32 * i as f32 / FFT as f32).sin(),
                im: 0.0,
            })
            .collect();
        transform(&mut signal, &roots);
        let peak = (1..FFT / 2)
            .max_by(|&a, &b| {
                signal[a]
                    .re
                    .hypot(signal[a].im)
                    .total_cmp(&signal[b].re.hypot(signal[b].im))
            })
            .unwrap();
        assert_eq!(peak, bin);
    }

    #[test]
    fn smoothing_preserves_a_real_tempo_change_and_removes_local_jitter() {
        let expected: Vec<_> = (0..100)
            .map(|i| {
                if i < 50 {
                    i as f64 * 0.85
                } else {
                    42.5 + (i - 50) as f64 * 0.43
                }
            })
            .collect();
        let observed: Vec<_> = expected
            .iter()
            .enumerate()
            .map(|(i, v)| v + if i % 2 == 0 { 0.03 } else { -0.03 })
            .collect();
        let fitted = smooth_clock(&observed, &vec![1.0; observed.len()]);
        assert!((fitted[30] - expected[30]).abs() < 0.05);
        assert!((fitted[80] - expected[80]).abs() < 0.05);
        assert!(fitted.windows(2).all(|v| v[1] > v[0]));
    }

    #[test]
    fn alignment_tracks_a_half_time_intro_without_skipping_written_sections() {
        let make = |indices: Vec<usize>| Frames {
            pitch: indices
                .iter()
                .map(|&p| {
                    let mut v = [0.0; FEATURES];
                    v[p] = 1.0;
                    v
                })
                .collect(),
            strength: vec![1.0; indices.len()],
            flux: vec![0.0; indices.len()],
        };
        let a = make((0..80).map(|i| (i / 4) % 12).collect());
        let b = make(
            (0..120)
                .map(|i| {
                    if i < 80 {
                        (i / 8) % 12
                    } else {
                        ((i - 80) / 4 + 10) % 12
                    }
                })
                .collect(),
        );
        let map = align_frames(&a, &b, 0.1).unwrap();
        assert!((map[20] - 4.0).abs() < 0.5);
        assert!((map[60] - 10.0).abs() < 0.5);
        assert!(map.windows(2).all(|v| v[1] > v[0]));
    }
}
