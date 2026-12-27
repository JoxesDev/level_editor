#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MelodyIssueKind {
    /// The melody rises or falls in pitch, but note lanes move in the opposite direction
    InvertedPitch,
    /// Audio sustains a stable melodic tone, but chart only has a short tap note
    HoldCandidate,
    /// Note placed at near-silent audio or without musical energy
    GhostNote,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MelodyAuditItem {
    pub kind: MelodyIssueKind,
    pub time_seconds: f32,
    pub tick: i64,
    pub lane: usize,
    pub detected_pitch_hz: Option<f32>,
    pub detected_note_name: Option<String>,
    pub message: String,
    pub suggestion: String,
    pub suggested_hold_length_ticks: Option<i64>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct MelodyAuditReport {
    pub total_notes_evaluated: usize,
    pub musical_coherence_percent: f32,
    pub items: Vec<MelodyAuditItem>,
}

/// Convert frequency in Hz to fractional MIDI note number (A4 = 440 Hz -> 69.0)
pub fn hz_to_midi(hz: f32) -> f32 {
    if hz <= 0.0 {
        return 0.0;
    }
    69.0 + 12.0 * (hz / 440.0).log2()
}

/// Convert fractional MIDI note number to standard note name with octave (e.g., "A4", "C#5")
pub fn midi_to_note_name(midi: f32) -> String {
    let note_names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let rounded = midi.round() as i32;
    if !(0..=127).contains(&rounded) {
        return format!("{midi:.1}");
    }
    let note_idx = (rounded % 12) as usize;
    let octave = (rounded / 12) - 1;
    format!("{}{}", note_names[note_idx], octave)
}

/// Calculate RMS energy in a window of audio samples
pub fn calculate_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&x| x * x).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

/// YIN fundamental frequency (f0) estimator.
/// Returns Option<(pitch_hz, confidence_0_to_1)>.
pub fn yin_pitch(
    samples: &[f32],
    sample_rate: u32,
    threshold: f32,
) -> Option<(f32, f32)> {
    let n = samples.len();
    if n < 512 || sample_rate == 0 {
        return None;
    }

    // Min and max lag corresponding to ~55 Hz (A1) and ~1200 Hz (D6)
    let min_lag = (sample_rate / 1200).max(2) as usize;
    let max_lag = (sample_rate / 55).min(n as u32 / 2) as usize;

    if min_lag >= max_lag || max_lag >= n / 2 {
        return None;
    }

    let w = max_lag;
    if w + max_lag > n {
        return None;
    }

    // Step 1 & 2: Difference function and Cumulative Mean Normalized Difference (CMNDF)
    let mut d_prime = vec![0.0_f32; max_lag + 1];
    d_prime[0] = 1.0;

    let mut running_sum = 0.0_f32;
    for tau in 1..=max_lag {
        let mut diff_sum = 0.0_f32;
        for j in 0..w {
            let delta = samples[j] - samples[j + tau];
            diff_sum += delta * delta;
        }
        running_sum += diff_sum;
        if running_sum > 0.0 {
            d_prime[tau] = diff_sum * (tau as f32) / running_sum;
        } else {
            d_prime[tau] = 1.0;
        }
    }

    // Step 3: Absolute thresholding
    let mut best_tau = None;
    for tau in min_lag..=max_lag {
        if d_prime[tau] < threshold {
            // Find the local minimum in this valley
            let mut curr = tau;
            while curr < max_lag && d_prime[curr + 1] < d_prime[curr] {
                curr += 1;
            }
            best_tau = Some(curr);
            break;
        }
    }

    // If no valley fell below threshold, find global minimum if acceptable
    let tau_found = match best_tau {
        Some(t) => t,
        None => {
            let mut min_idx = min_lag;
            let mut min_val = d_prime[min_lag];
            for (tau, &val) in d_prime.iter().enumerate().take(max_lag + 1).skip(min_lag + 1) {
                if val < min_val {
                    min_val = val;
                    min_idx = tau;
                }
            }
            if min_val < 0.35 {
                min_idx
            } else {
                return None; // No periodic pitch detected
            }
        }
    };

    // Step 4: Parabolic interpolation for sub-sample accuracy
    let tau_refined = if tau_found > min_lag && tau_found < max_lag {
        let s0 = d_prime[tau_found - 1];
        let s1 = d_prime[tau_found];
        let s2 = d_prime[tau_found + 1];
        let denom = 2.0 * (s0 - 2.0 * s1 + s2);
        if denom.abs() > 1e-6 {
            let delta = (s0 - s2) / denom;
            tau_found as f32 + delta
        } else {
            tau_found as f32
        }
    } else {
        tau_found as f32
    };

    if tau_refined <= 0.0 {
        return None;
    }

    let f0 = sample_rate as f32 / tau_refined;
    let confidence = (1.0 - d_prime[tau_found].clamp(0.0, 1.0)).max(0.0);

    if (50.0..=1300.0).contains(&f0) && confidence >= 0.40 {
        Some((f0, confidence))
    } else {
        None
    }
}

/// Detects how long a pitch tone and energy sustain from a starting time in seconds.
pub fn measure_sustain_duration(
    samples: &[f32],
    sample_rate: u32,
    start_sec: f32,
    base_f0: f32,
    base_rms: f32,
    max_duration_sec: f32,
) -> f32 {
    let step_sec = 0.08_f32;
    let mut current_sec = start_sec + step_sec;
    let base_midi = hz_to_midi(base_f0);
    let mut sustained_sec = 0.0_f32;

    let window_samples = 2048;
    while current_sec <= start_sec + max_duration_sec {
        let start_idx = (current_sec * sample_rate as f32) as usize;
        if start_idx + window_samples >= samples.len() {
            break;
        }

        let slice = &samples[start_idx..start_idx + window_samples];
        let rms = calculate_rms(slice);
        // Energy dropped below 25% of note attack
        if rms < base_rms * 0.25 {
            break;
        }

        if let Some((f0, conf)) = yin_pitch(slice, sample_rate, 0.20) {
            let midi = hz_to_midi(f0);
            if conf >= 0.45 && (midi - base_midi).abs() <= 1.5 {
                sustained_sec += step_sec;
                current_sec += step_sec;
                continue;
            }
        }
        break;
    }

    sustained_sec
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NoteAuditInput {
    pub tick: i64,
    pub lane: usize,
    pub length: i64,
}

/// Run a complete melodic and musical audit on user chart notes against decoded audio.
pub fn audit_melody_vs_notes(
    samples: &[f32],
    sample_rate: u32,
    notes: &[NoteAuditInput],
    tick_to_seconds: impl Fn(i64) -> f32,
    seconds_to_tick: impl Fn(f32) -> i64,
) -> MelodyAuditReport {
    let mut report = MelodyAuditReport::default();
    if samples.is_empty() || sample_rate == 0 || notes.is_empty() {
        return report;
    }

    report.total_notes_evaluated = notes.len();

    // Compute track average RMS (downsampled check)
    let step = 4096;
    let mut total_rms_sum = 0.0_f32;
    let mut rms_count = 0;
    for i in (0..samples.len().saturating_sub(2048)).step_by(step) {
        total_rms_sum += calculate_rms(&samples[i..i + 2048]);
        rms_count += 1;
    }
    let avg_track_rms = if rms_count > 0 {
        total_rms_sum / rms_count as f32
    } else {
        0.05
    };

    let window_size = 2048;
    struct NoteAnalysis {
        sec: f32,
        tick: i64,
        lane: usize,
        length: i64,
        pitch: Option<(f32, f32)>, // (hz, conf)
        rms: f32,
    }

    let mut analyzed: Vec<NoteAnalysis> = Vec::with_capacity(notes.len());

    for note in notes {
        let sec = tick_to_seconds(note.tick);
        let sample_idx = (sec * sample_rate as f32) as usize;

        if sample_idx + window_size < samples.len() {
            let slice = &samples[sample_idx..sample_idx + window_size];
            let rms = calculate_rms(slice);
            let pitch = yin_pitch(slice, sample_rate, 0.18);
            analyzed.push(NoteAnalysis {
                sec,
                tick: note.tick,
                lane: note.lane,
                length: note.length,
                pitch,
                rms,
            });
        } else {
            analyzed.push(NoteAnalysis {
                sec,
                tick: note.tick,
                lane: note.lane,
                length: note.length,
                pitch: None,
                rms: 0.0,
            });
        }
    }

    let mut penalty_points = 0.0_f32;

    // 1. Audit Ghost Notes (notes in near-silence)
    for n in &analyzed {
        if n.rms < avg_track_rms * 0.10 && avg_track_rms > 0.005 {
            report.items.push(MelodyAuditItem {
                kind: MelodyIssueKind::GhostNote,
                time_seconds: n.sec,
                tick: n.tick,
                lane: n.lane,
                detected_pitch_hz: None,
                detected_note_name: None,
                message: format!(
                    "Posible nota fantasma en carril {}: la energía de audio es casi nula.",
                    n.lane + 1
                ),
                suggestion: "Verifica si en este compás la música hace una pausa o silencio."
                    .to_string(),
                suggested_hold_length_ticks: None,
            });
            penalty_points += 1.0;
        }
    }

    // 2. Audit Inverted Pitch Direction between consecutive notes
    for i in 0..analyzed.len().saturating_sub(1) {
        let n1 = &analyzed[i];
        let n2 = &analyzed[i + 1];

        let dt = n2.sec - n1.sec;
        // Only evaluate notes that are part of the same phrase (within 0.06s to 1.25s)
        if (0.06..=1.25).contains(&dt) {
            if let (Some((f1, conf1)), Some((f2, conf2))) = (n1.pitch, n2.pitch) {
                if conf1 >= 0.50 && conf2 >= 0.50 {
                    let midi1 = hz_to_midi(f1);
                    let midi2 = hz_to_midi(f2);
                    let delta_midi = midi2 - midi1;
                    let delta_lane = n2.lane as i32 - n1.lane as i32;

                    let note_name1 = midi_to_note_name(midi1);
                    let note_name2 = midi_to_note_name(midi2);

                    // Melody rises by >= 2.0 semitones, but lane went LEFT
                    if delta_midi >= 2.0 && delta_lane < 0 {
                        report.items.push(MelodyAuditItem {
                            kind: MelodyIssueKind::InvertedPitch,
                            time_seconds: n2.sec,
                            tick: n2.tick,
                            lane: n2.lane,
                            detected_pitch_hz: Some(f2),
                            detected_note_name: Some(note_name2.clone()),
                            message: format!(
                                "Dirección melódica invertida: la melodía sube de tono ({note_name1} -> {note_name2}, +{:.1} semitonos), pero las notas descienden del carril {} al {}.",
                                delta_midi,
                                n1.lane + 1,
                                n2.lane + 1
                            ),
                            suggestion: format!(
                                "Para que la jugabilidad sea intuitiva, mueve la nota del carril {} a un carril a la derecha (>= Carril {}).",
                                n2.lane + 1,
                                n1.lane + 1
                            ),
                            suggested_hold_length_ticks: None,
                        });
                        penalty_points += 1.5;
                    }
                    // Melody falls by >= 2.0 semitones, but lane went RIGHT
                    else if delta_midi <= -2.0 && delta_lane > 0 {
                        report.items.push(MelodyAuditItem {
                            kind: MelodyIssueKind::InvertedPitch,
                            time_seconds: n2.sec,
                            tick: n2.tick,
                            lane: n2.lane,
                            detected_pitch_hz: Some(f2),
                            detected_note_name: Some(note_name2.clone()),
                            message: format!(
                                "Dirección melódica invertida: la melodía baja de tono ({note_name1} -> {note_name2}, {:.1} semitonos), pero las notas suben del carril {} al {}.",
                                delta_midi,
                                n1.lane + 1,
                                n2.lane + 1
                            ),
                            suggestion: format!(
                                "Para acompañar la caída de tono, mueve la nota del carril {} a un carril a la izquierda (<= Carril {}).",
                                n2.lane + 1,
                                n1.lane + 1
                            ),
                            suggested_hold_length_ticks: None,
                        });
                        penalty_points += 1.5;
                    }
                }
            }
        }
    }

    // 3. Audit Hold Candidates (tap notes that match prolonged sustained tones)
    for n in &analyzed {
        if n.length == 0 {
            if let Some((f0, conf)) = n.pitch {
                if conf >= 0.55 && n.rms >= avg_track_rms * 0.35 {
                    let sustain_sec = measure_sustain_duration(
                        samples,
                        sample_rate,
                        n.sec,
                        f0,
                        n.rms,
                        2.5,
                    );
                    // Sustained melodic tone for at least 0.45 seconds
                    if sustain_sec >= 0.45 {
                        let note_name = midi_to_note_name(hz_to_midi(f0));
                        let end_sec = n.sec + sustain_sec;
                        let end_tick = seconds_to_tick(end_sec);
                        let hold_len = (end_tick - n.tick).max(1);

                        report.items.push(MelodyAuditItem {
                            kind: MelodyIssueKind::HoldCandidate,
                            time_seconds: n.sec,
                            tick: n.tick,
                            lane: n.lane,
                            detected_pitch_hz: Some(f0),
                            detected_note_name: Some(note_name.clone()),
                            message: format!(
                                "Nota sostenida detectada: el tono {note_name} ({:.1} Hz) se mantiene estable durante {:.2} s.",
                                f0, sustain_sec
                            ),
                            suggestion: format!(
                                "Convierte esta nota simple en una nota sostenida (Hold Note) de ~{hold_len} ticks."
                            ),
                            suggested_hold_length_ticks: Some(hold_len),
                        });
                        penalty_points += 0.8;
                    }
                }
            }
        }
    }

    // Sort items chronologically by timestamp
    report
        .items
        .sort_by(|a, b| a.time_seconds.partial_cmp(&b.time_seconds).unwrap());

    // Compute musical coherence score (100% minus penalties normalized by note count)
    let max_penalty = (report.total_notes_evaluated as f32 * 1.5).max(1.0);
    let ratio = (1.0 - (penalty_points / max_penalty)).clamp(0.0, 1.0);
    report.musical_coherence_percent = (ratio * 100.0).round();

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn test_yin_detects_pure_sine_wave_pitches() {
        let sample_rate = 44100;
        let test_freqs = [220.0, 440.0, 880.0];

        for &freq in &test_freqs {
            let num_samples = 4096;
            let mut samples = Vec::with_capacity(num_samples);
            for i in 0..num_samples {
                let t = i as f32 / sample_rate as f32;
                samples.push((2.0 * PI * freq * t).sin());
            }

            let result = yin_pitch(&samples, sample_rate, 0.15);
            assert!(result.is_some(), "Should detect pitch for {freq} Hz");
            let (f0, conf) = result.unwrap();
            assert!(
                (f0 - freq).abs() < 3.0,
                "Detected pitch {f0} should be within 3 Hz of {freq}"
            );
            assert!(conf > 0.85, "Confidence should be high for pure sine");
        }
    }

    #[test]
    fn test_hz_to_midi_and_note_names() {
        assert_eq!(hz_to_midi(440.0).round() as i32, 69);
        assert_eq!(midi_to_note_name(69.0), "A4");
        assert_eq!(midi_to_note_name(60.0), "C4");
        assert_eq!(midi_to_note_name(61.0), "C#4");
    }

    #[test]
    fn test_audit_flags_inverted_pitch_direction() {
        let sample_rate = 44100;
        let mut samples = vec![0.0_f32; sample_rate as usize * 3];

        // 0.0s to 1.0s: 261.63 Hz (C4)
        for (i, sample) in samples.iter_mut().enumerate().take(sample_rate as usize) {
            let t = i as f32 / sample_rate as f32;
            *sample = (2.0 * PI * 261.63 * t).sin();
        }
        // 1.0s to 2.0s: 440.00 Hz (A4 - much higher pitch)
        for (i, sample) in samples
            .iter_mut()
            .enumerate()
            .take(sample_rate as usize * 2)
            .skip(sample_rate as usize)
        {
            let t = i as f32 / sample_rate as f32;
            *sample = (2.0 * PI * 440.00 * t).sin();
        }

        // Note 1 at t=0.1s on Lane 3 (right)
        // Note 2 at t=1.1s on Lane 0 (left) -> Inverted! Pitch went UP from C4 to A4, but lane went LEFT from 3 to 0
        let notes = vec![
            NoteAuditInput {
                tick: 0,
                lane: 3,
                length: 0,
            },
            NoteAuditInput {
                tick: 480,
                lane: 0,
                length: 0,
            },
        ];

        let tick_to_sec = |tick: i64| tick as f32 / 480.0;
        let sec_to_tick = |sec: f32| (sec * 480.0) as i64;

        let report = audit_melody_vs_notes(&samples, sample_rate, &notes, tick_to_sec, sec_to_tick);
        assert!(!report.items.is_empty());
        let inverted = report
            .items
            .iter()
            .find(|item| item.kind == MelodyIssueKind::InvertedPitch);
        assert!(inverted.is_some(), "Must detect inverted pitch direction");
    }
}
