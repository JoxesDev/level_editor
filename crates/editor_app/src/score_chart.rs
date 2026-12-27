use crate::score_alignment::{self, Alignment, SyncReport};
use editor_audio::{
    decode_audio_file,
    stem_evidence::{StemEvidence, StemRejection},
};
use editor_core::document::{BpmChange, Note, ProjectDocument, TimeSignatureChange};
use editor_formats::musicxml::{DrumSound, MusicXmlFile, MusicXmlScore, ScoreContent, ScoreSound};
use editor_timing::converter::TimingEngine;
use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const RELEASE_GAP: f32 = 0.077;
const MIN_HOLD: f32 = 0.23;
const VOICE_PHRASE_GAP: f32 = 0.69;
pub(crate) const DRUM_MIN_ATTACK_GAP_MS: u32 = 100;
const DRUM_ALTERNATE_GAP: f32 = 0.20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Instrument {
    #[default]
    Keyboard,
    Bass,
    Drums,
    Vocals,
    Guitar,
}

impl Instrument {
    pub const ALL: [Self; 5] = [
        Self::Keyboard,
        Self::Bass,
        Self::Drums,
        Self::Vocals,
        Self::Guitar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "Teclado",
            Self::Bass => "Bajo",
            Self::Drums => "Batería",
            Self::Vocals => "Voces",
            Self::Guitar => "Guitarra",
        }
    }

    pub fn stem_id(self) -> &'static str {
        match self {
            Self::Keyboard => "keys",
            Self::Bass => "bass",
            Self::Drums => "drums",
            Self::Vocals => "vocals",
            Self::Guitar => "guitar",
        }
    }

    pub fn track_name(self) -> &'static str {
        match self {
            Self::Keyboard => "ExpertKeyboard",
            Self::Bass => "ExpertBass",
            Self::Drums => "ExpertDrums",
            Self::Vocals => "ExpertVocals",
            Self::Guitar => "ExpertSingle",
        }
    }

    pub(crate) fn part_names(self) -> &'static [&'static str] {
        match self {
            Self::Keyboard => &["key", "piano", "teclado", "synth"],
            Self::Bass => &["bass", "bajo"],
            Self::Drums => &["drum", "perc", "batería"],
            Self::Vocals => &["voice", "vocal", "voz", "voces"],
            Self::Guitar => &["guitar", "guitarra"],
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ProjectTiming {
    resolution: u32,
    offset: f32,
    bpm_changes: Vec<BpmChange>,
}

impl From<&ProjectDocument> for ProjectTiming {
    fn from(document: &ProjectDocument) -> Self {
        Self {
            resolution: if document.resolution == 0 {
                192
            } else {
                document.resolution
            },
            offset: document.offset,
            bpm_changes: document.bpm_changes.clone(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ImportOptions {
    pub instrument: Instrument,
    pub offset_ms: i32,
    pub use_score_timing: bool,
    pub comparison: ComparisonMode,
    pub drum_sounds: BTreeSet<DrumSound>,
    pub automatic_sync: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ComparisonMode {
    #[default]
    Balanced,
    Strict,
    KeepAttacks,
}

impl ComparisonMode {
    pub const ALL: [Self; 3] = [Self::Balanced, Self::Strict, Self::KeepAttacks];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Equilibrado",
            Self::Strict => "Estricto",
            Self::KeepAttacks => "Conservar ataques",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Balanced => "Quita los ataques en silencio. Si se oye señal pero la altura es dudosa, conserva el ataque para revisión.",
            Self::Strict => "También descarta las alturas de teclado y guitarra que el stem no confirma.",
            Self::KeepAttacks => "Conserva los ataques escritos dentro del audio, incluso si el stem está en silencio.",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub part_name: String,
    pub instrument: Instrument,
    pub notes: Vec<Note>,
    pub adopted_timing: Option<(Vec<BpmChange>, Vec<TimeSignatureChange>)>,
    pub score_bpm: f32,
    pub score_notes: usize,
    pub score_attacks: usize,
    pub silence: usize,
    pub mismatch: usize,
    pub pitch_uncertain: usize,
    pub quiet_retained: usize,
    pub outside: usize,
    pub trimmed: usize,
    pub reduced: usize,
    pub affected_measures: BTreeMap<usize, MeasureReview>,
    pub audio_after_score: bool,
    pub adopted_offset: Option<f32>,
    pub sync: SyncReport,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct MeasureReview {
    pub dropped: usize,
    pub uncertain: usize,
}

#[derive(Clone, Copy)]
struct Candidate {
    sound: ScoreSound,
    length: i64,
    strength: f32,
    pitch_confirmed: bool,
    on_beat: bool,
    keyboard_hand: Option<usize>,
}

pub fn analyze(
    file: &MusicXmlFile,
    part: usize,
    content: &ScoreContent,
    stem_path: &Path,
    project: ProjectTiming,
    options: ImportOptions,
) -> Result<Draft, String> {
    let default_timing =
        TimingEngine::new(project.resolution, project.offset, &project.bpm_changes);
    let score = file.read_part(
        project.resolution,
        default_timing.bpm_at_tick(0),
        part,
        content,
    )?;
    let audio =
        decode_audio_file(stem_path).map_err(|err| format!("No se pudo leer el stem: {err}"))?;
    let evidence = StemEvidence::new(
        &audio.mono_samples,
        audio.sample_rate,
        options.instrument == Instrument::Bass,
    );
    let alignment = options.automatic_sync.then(|| {
        score_alignment::estimate_with_reference(
            &score,
            &audio.mono_samples,
            audio.sample_rate,
            project.resolution,
            options.offset_ms as f32 / 1000.0,
            Some((project.offset, &project.bpm_changes)),
        )
    });
    Ok(build_aligned_draft(
        score, &evidence, project, options, alignment,
    ))
}

#[cfg(test)]
fn build_draft(
    score: MusicXmlScore,
    evidence: &StemEvidence<'_>,
    project: ProjectTiming,
    options: ImportOptions,
) -> Draft {
    build_aligned_draft(score, evidence, project, options, None)
}

fn build_aligned_draft(
    score: MusicXmlScore,
    evidence: &StemEvidence<'_>,
    project: ProjectTiming,
    options: ImportOptions,
    alignment: Option<Alignment>,
) -> Draft {
    let instrument = options.instrument;
    let offset = options.offset_ms as f32 / 1000.0;
    let (aligned_timing, aligned_tempos, sync, source_offset) = alignment
        .map(|a| (a.timing, a.tempos, a.report, a.offset))
        .unwrap_or_else(|| (None, Vec::new(), SyncReport::default(), offset));
    let source_bpms = if aligned_timing.is_some() {
        &aligned_tempos
    } else {
        &score.tempos
    };
    let source_timing = aligned_timing
        .unwrap_or_else(|| TimingEngine::new(project.resolution, source_offset, &score.tempos));
    let target_bpms = if options.use_score_timing {
        source_bpms
    } else {
        &project.bpm_changes
    };
    let target_offset = if options.use_score_timing {
        source_offset
    } else {
        project.offset
    };
    let target_timing = TimingEngine::new(project.resolution, target_offset, target_bpms);
    let same_timing = options.use_score_timing;
    let mut draft = Draft {
        part_name: score.part_name,
        instrument,
        notes: Vec::new(),
        adopted_timing: None,
        score_bpm: score.tempos.first().map(|b| b.bpm).unwrap_or(120.0),
        score_notes: score.notes.len(),
        score_attacks: score.notes.chunk_by(|a, b| a.start == b.start).count(),
        silence: 0,
        mismatch: 0,
        pitch_uncertain: 0,
        quiet_retained: 0,
        outside: 0,
        trimmed: 0,
        reduced: 0,
        affected_measures: BTreeMap::new(),
        audio_after_score: evidence
            .has_audio_after(source_timing.tick_to_seconds(score.end_tick) + 0.15),
        adopted_offset: options.use_score_timing.then_some(source_offset),
        sync,
    };
    let mut candidates: BTreeMap<i64, Vec<Candidate>> = BTreeMap::new();
    for note in score.notes {
        if instrument == Instrument::Drums
            && !matches!(note.sound, ScoreSound::Drum(sound) if options.drum_sounds.contains(&sound))
        {
            draft.reduced += 1;
            continue;
        }
        let start = source_timing.tick_to_seconds(note.start);
        let end = source_timing.tick_to_seconds(note.end);
        let pitch = match note.sound {
            ScoreSound::Pitch(pitch)
                if matches!(instrument, Instrument::Keyboard | Instrument::Guitar) =>
            {
                Some(pitch)
            }
            _ => None,
        };
        let result = if start < target_timing.tick_to_seconds(0) - 0.005 {
            Err(StemRejection::OutsideAudio)
        } else {
            evidence.check(start, end, pitch)
        };
        let (audible_end, strength, pitch_confirmed) = match result {
            Ok(support) if support.pitch_confirmed => (support.end, support.strength, true),
            Ok(support) if options.comparison != ComparisonMode::Strict => {
                draft.pitch_uncertain += 1;
                draft
                    .affected_measures
                    .entry(note.measure)
                    .or_default()
                    .uncertain += 1;
                (support.end, support.strength, false)
            }
            Ok(_) => {
                draft.mismatch += 1;
                draft
                    .affected_measures
                    .entry(note.measure)
                    .or_default()
                    .dropped += 1;
                continue;
            }
            Err(StemRejection::Quiet) if options.comparison == ComparisonMode::KeepAttacks => {
                draft.quiet_retained += 1;
                draft
                    .affected_measures
                    .entry(note.measure)
                    .or_default()
                    .uncertain += 1;
                (start, 0.0, false)
            }
            Err(reason) => {
                match reason {
                    StemRejection::OutsideAudio => draft.outside += 1,
                    StemRejection::Quiet => draft.silence += 1,
                }
                draft
                    .affected_measures
                    .entry(note.measure)
                    .or_default()
                    .dropped += 1;
                continue;
            }
        };
        let tick = if same_timing {
            note.start
        } else {
            target_timing.seconds_to_tick(start)
        };
        let authored_hold = instrument != Instrument::Drums && end - start >= MIN_HOLD;
        if authored_hold && end - audible_end >= 0.045 {
            draft.trimmed += 1;
        }
        let length = if authored_hold {
            // Unity times a hold at its attack BPM, including when it crosses a tempo change.
            ((audible_end - start).max(0.0)
                * target_timing.bpm_at_tick(tick)
                * project.resolution as f32
                / 60.0)
                .round() as i64
        } else {
            0
        };
        candidates.entry(tick).or_default().push(Candidate {
            sound: note.sound,
            length,
            strength,
            pitch_confirmed,
            on_beat: note.start.rem_euclid(i64::from(project.resolution)) == 0,
            keyboard_hand: if instrument == Instrument::Keyboard {
                match note.staff {
                    Some(1) => Some(1),
                    Some(2) => Some(0),
                    _ => None,
                }
            } else {
                None
            },
        });
    }
    if instrument == Instrument::Drums {
        space_drum_attacks(&mut candidates, &target_timing, &mut draft.reduced);
    }
    draft.notes = arrange(
        instrument,
        candidates,
        &target_timing,
        target_bpms,
        &mut draft.reduced,
    );
    if options.use_score_timing {
        draft.adopted_timing = Some((
            if aligned_tempos.is_empty() {
                score.tempos
            } else {
                aligned_tempos
            },
            score.meters,
        ));
    }
    draft
}

fn space_drum_attacks(
    groups: &mut BTreeMap<i64, Vec<Candidate>>,
    timing: &TimingEngine,
    reduced: &mut usize,
) {
    // Preserve the beat first, then prefer snare hits when offbeat attacks compete.
    let mut priority: Vec<_> = groups
        .iter()
        .map(|(&tick, notes)| {
            let on_beat = notes.iter().any(|note| note.on_beat);
            let has_snare = notes
                .iter()
                .any(|note| note.sound == ScoreSound::Drum(DrumSound::Snare));
            (Reverse(on_beat), Reverse(has_snare), tick)
        })
        .collect();
    priority.sort_unstable();

    let min_gap = DRUM_MIN_ATTACK_GAP_MS as f32 / 1000.0;
    let mut kept = BTreeSet::new();
    for (_, _, tick) in priority {
        let at = timing.tick_to_seconds(tick);
        let too_close = kept
            .range(..tick)
            .next_back()
            .into_iter()
            .chain(kept.range(tick..).next())
            .any(|&neighbor| (at - timing.tick_to_seconds(neighbor)).abs() < min_gap);
        if !too_close {
            kept.insert(tick);
        }
    }
    groups.retain(|tick, notes| {
        let keep = kept.contains(tick);
        if !keep {
            *reduced += notes.len();
        }
        keep
    });
}

fn drum_lane(sound: DrumSound) -> (u32, u32) {
    match sound {
        DrumSound::Kick => (0, 5),
        DrumSound::Snare => (1, 4),
        DrumSound::HiHat => (2, 1),
        DrumSound::Tom => (3, 3),
        DrumSound::Other => (4, 2),
    }
}

fn preferred_lane(candidate: Candidate, pitch_range: (u8, u8)) -> u32 {
    match candidate.sound {
        ScoreSound::Drum(drum) => drum_lane(drum).0,
        ScoreSound::Pitch(pitch) => {
            let (low, high) = pitch_range;
            if low == high {
                return 2;
            }
            let distance = u32::from(pitch.clamp(low, high) - low);
            let width = u32::from(high - low);
            (distance * 4 + width / 2) / width
        }
    }
}

fn choose_hand(lane: u32, hand: usize) -> u32 {
    if hand == 0 {
        lane.min(1)
    } else {
        lane.max(2)
    }
}

fn guitar_lane(pitch: u8, preferred: u32, previous: Option<(u8, u32)>) -> u32 {
    let Some((previous_pitch, previous_lane)) = previous else {
        return preferred;
    };
    match pitch.cmp(&previous_pitch) {
        Ordering::Equal => previous_lane,
        Ordering::Less if previous_lane > 0 => preferred.min(previous_lane - 1),
        Ordering::Greater if previous_lane < 4 => preferred.max(previous_lane + 1),
        // At the edge of the five lanes, use the adjacent lane to show the pitch change.
        Ordering::Less => 1,
        Ordering::Greater => 3,
    }
}

fn staff_candidate(notes: &[Candidate], hand: usize) -> Option<Candidate> {
    notes
        .iter()
        .filter(|note| note.keyboard_hand == Some(hand))
        .copied()
        .max_by_key(|note| match note.sound {
            ScoreSound::Pitch(pitch) => {
                if hand == 0 {
                    127 - pitch
                } else {
                    pitch
                }
            }
            _ => 0,
        })
}

fn staff_palette(
    groups: &BTreeMap<i64, Vec<Candidate>>,
    hand: usize,
    timing: &TimingEngine,
) -> BTreeMap<u8, u32> {
    let mut frequency = BTreeMap::<u8, f32>::new();
    let mut edges = BTreeMap::<(u8, u8), f32>::new();
    let mut previous = None;
    for (&tick, notes) in groups {
        let Some(note) = staff_candidate(notes, hand) else {
            continue;
        };
        let ScoreSound::Pitch(pitch) = note.sound else {
            continue;
        };
        *frequency.entry(pitch).or_default() += 1.0;
        if let Some((last_tick, last_pitch)) = previous {
            if pitch != last_pitch
                && timing.tick_to_seconds(tick) - timing.tick_to_seconds(last_tick) < 4.0
            {
                *edges
                    .entry((pitch.min(last_pitch), pitch.max(last_pitch)))
                    .or_default() += 1.0;
            }
        }
        previous = Some((tick, pitch));
    }
    if frequency.is_empty() {
        return BTreeMap::new();
    }
    let count = if hand == 0 { 2 } else { 3 };
    let total = frequency.values().sum::<f32>();
    let mut cumulative = 0.0;
    let targets: BTreeMap<_, _> = frequency
        .iter()
        .map(|(&pitch, &weight)| {
            let target = (cumulative + weight / 2.0) / total * (count - 1) as f32;
            cumulative += weight;
            (pitch, target)
        })
        .collect();
    let edge_cost = |a: u8, b: u8, ca: u32, cb: u32| {
        if ca == cb {
            5.0
        } else if (i32::from(a) - i32::from(b)) * (ca as i32 - cb as i32) < 0 {
            0.3
        } else {
            0.0
        }
    };
    let total_cost = |colors: &BTreeMap<u8, u32>| {
        frequency
            .iter()
            .map(|(p, w)| 0.20 * w * (colors[p] as f32 - targets[p]).powi(2))
            .sum::<f32>()
            + edges
                .iter()
                .map(|(&(a, b), w)| w * edge_cost(a, b, colors[&a], colors[&b]))
                .sum::<f32>()
    };
    let mut best: Option<(f32, BTreeMap<u8, u32>)> = None;
    // Deterministic finite-palette fitting preserves repeated pitches and
    // represents adjacent note changes whenever two/three keys allow it.
    for seed in 0..24_u32 {
        let mut colors: BTreeMap<_, _> = frequency
            .keys()
            .map(|&p| {
                (
                    p,
                    if seed == 0 {
                        targets[&p].round() as u32
                    } else {
                        (u32::from(p) * 11 + seed * (u32::from(p) + 3)) % count
                    },
                )
            })
            .collect();
        for _ in 0..40 {
            let mut changed = false;
            for (&pitch, &weight) in &frequency {
                let color = (0..count)
                    .min_by(|&a, &b| {
                        let cost = |c| {
                            0.20 * weight * (c as f32 - targets[&pitch]).powi(2)
                                + edges
                                    .iter()
                                    .filter_map(|(&(p, q), w)| {
                                        if p == pitch {
                                            Some(w * edge_cost(p, q, c, colors[&q]))
                                        } else if q == pitch {
                                            Some(w * edge_cost(p, q, colors[&p], c))
                                        } else {
                                            None
                                        }
                                    })
                                    .sum::<f32>()
                        };
                        cost(a).total_cmp(&cost(b)).then(a.cmp(&b))
                    })
                    .unwrap();
                if colors[&pitch] != color {
                    colors.insert(pitch, color);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let cost = total_cost(&colors);
        if best.as_ref().is_none_or(|(old, _)| cost < *old) {
            best = Some((cost, colors));
        }
    }
    best.unwrap()
        .1
        .into_iter()
        .map(|(pitch, lane)| (pitch, lane + if hand == 0 { 0 } else { 2 }))
        .collect()
}

fn arrange(
    instrument: Instrument,
    groups: BTreeMap<i64, Vec<Candidate>>,
    timing: &TimingEngine,
    _target_bpms: &[BpmChange],
    reduced: &mut usize,
) -> Vec<Note> {
    let mut pitches: Vec<_> = groups
        .values()
        .flatten()
        .filter_map(|note| match note.sound {
            ScoreSound::Pitch(pitch) => Some(pitch),
            ScoreSound::Drum(_) => None,
        })
        .collect();
    pitches.sort_unstable();
    let pitch_range = if pitches.is_empty() {
        (0, 0)
    } else {
        (
            pitches[pitches.len() / 10],
            pitches[((pitches.len() - 1) * 9).div_ceil(10)],
        )
    };
    let mut assigned = Vec::with_capacity(groups.len());
    let keyboard_palettes: [BTreeMap<u8, u32>; 2] =
        std::array::from_fn(|hand| staff_palette(&groups, hand, timing));
    let mut voice_counts = [0_usize; 2];
    let mut last_voice: Option<(f32, usize)> = None;
    let mut last_single: Option<(f32, usize)> = None;
    let mut last_guitar_note = None;
    for (tick, mut notes) in groups {
        let initial = notes.len();
        notes.sort_by(|a, b| {
            let priority = |note: &Candidate| match note.sound {
                ScoreSound::Drum(drum) => drum_lane(drum).1,
                _ => 0,
            };
            priority(b)
                .cmp(&priority(a))
                .then_with(|| b.pitch_confirmed.cmp(&a.pitch_confirmed))
                .then_with(|| b.strength.total_cmp(&a.strength))
        });
        let first = notes[0];
        let staff_keyboard = instrument == Instrument::Keyboard
            && notes.iter().all(|note| note.keyboard_hand.is_some());
        let second = if instrument == Instrument::Vocals {
            None
        } else {
            notes
                .iter()
                .copied()
                .skip(1)
                .find(|note| note.sound != first.sound)
        };
        let now = timing.tick_to_seconds(tick);
        let base = preferred_lane(first, pitch_range);
        let mut lanes = Vec::with_capacity(2);
        if staff_keyboard {
            // Preserve the two written parts. A treble chord is one right-hand
            // attack, not an invented bass attack; bass and melody release independently.
            for (hand, palette) in keyboard_palettes.iter().enumerate() {
                if let Some(note) = staff_candidate(&notes, hand) {
                    let pitch = match note.sound {
                        ScoreSound::Pitch(pitch) => pitch,
                        _ => 60,
                    };
                    lanes.push((
                        palette
                            .get(&pitch)
                            .copied()
                            .unwrap_or(if hand == 0 { 0 } else { 2 }),
                        note.length,
                    ));
                }
            }
            last_single = None;
        } else if instrument == Instrument::Vocals {
            let hand = if let Some((_, hand)) =
                last_voice.filter(|(then, _)| now - then < VOICE_PHRASE_GAP)
            {
                1 - hand
            } else {
                usize::from(voice_counts[1] < voice_counts[0])
            };
            voice_counts[hand] += 1;
            last_voice = Some((now, hand));
            let lane = match first.sound {
                ScoreSound::Pitch(pitch) if pitch_range.0 < pitch_range.1 => {
                    let width = u32::from(pitch_range.1 - pitch_range.0);
                    let position =
                        u32::from(pitch.clamp(pitch_range.0, pitch_range.1) - pitch_range.0);
                    if hand == 0 {
                        (position + width / 2) / width
                    } else {
                        2 + (position * 2 + width / 2) / width
                    }
                }
                _ => choose_hand(base, hand),
            };
            lanes.push((lane, first.length));
        } else if let Some(second) = second {
            let preferred = preferred_lane(second, pitch_range);
            let hand = usize::from(base >= 2);
            let (first_lane, second_lane) = match (instrument, first.sound, second.sound) {
                (Instrument::Keyboard, ScoreSound::Pitch(a), ScoreSound::Pitch(b)) => {
                    let left = usize::from(a > b);
                    (choose_hand(base, left), choose_hand(preferred, 1 - left))
                }
                _ => (base, choose_hand(preferred, 1 - hand)),
            };
            lanes.extend([(first_lane, first.length), (second_lane, second.length)]);
            last_single = None;
            last_guitar_note = None;
        } else {
            let base =
                if let (Instrument::Guitar, ScoreSound::Pitch(pitch)) = (instrument, first.sound) {
                    let lane = guitar_lane(pitch, base, last_guitar_note);
                    last_guitar_note = Some((pitch, lane));
                    lane
                } else {
                    last_guitar_note = None;
                    base
                };
            let hand = usize::from(base >= 2);
            let alternate_gap = match instrument {
                Instrument::Bass => 0.10,
                Instrument::Drums => DRUM_ALTERNATE_GAP,
                _ => 0.0,
            };
            let hand = if last_single
                .is_some_and(|(then, previous)| now - then < alternate_gap && hand == previous)
            {
                1 - hand
            } else {
                hand
            };
            lanes.push((choose_hand(base, hand), first.length));
            last_single = Some((now, hand));
        }
        *reduced += initial - lanes.len();
        assigned.push((tick, lanes, staff_keyboard));
    }

    let mut result = Vec::new();
    let mut next_by_hand = [None, None];
    let mut next_attack = None;
    for (tick, lanes, staff_keyboard) in assigned.into_iter().rev() {
        let future_lanes = next_by_hand;
        let bound = |lane: u32, length: i64| -> i64 {
            let hand = usize::from(lane >= 2);
            let next_tick = if instrument == Instrument::Bass {
                next_attack
            } else {
                future_lanes[hand]
            };
            let mut bounded = length;
            if let Some(next) = next_tick {
                let gap_start = timing.tick_to_seconds(next) - RELEASE_GAP;
                let duration = (gap_start - timing.tick_to_seconds(tick)).max(0.0);
                let cap = (duration * timing.bpm_at_tick(tick) * timing.resolution() as f32 / 60.0)
                    .floor() as i64;
                bounded = bounded
                    .min(cap)
                    .min(next.saturating_sub(tick).saturating_sub(1));
            }
            let length = bounded.max(0);
            if timing.hold_duration_unity_compat(tick, length) >= MIN_HOLD {
                length
            } else {
                0
            }
        };
        let shared_length = (instrument == Instrument::Keyboard
            && lanes.len() == 2
            && !staff_keyboard)
            .then(|| {
                lanes
                    .iter()
                    .map(|&(lane, length)| bound(lane, length))
                    .min()
                    .unwrap_or(0)
            });
        for (lane, authored_length) in lanes {
            let length = shared_length.unwrap_or_else(|| bound(lane, authored_length));
            result.push(if length == 0 {
                Note::new_tap(tick, lane)
            } else {
                Note::new_hold(tick, lane, length)
            });
            next_by_hand[usize::from(lane >= 2)] = Some(tick);
        }
        next_attack = Some(tick);
    }
    result.sort_by_key(|note| (note.tick, note.lane));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staff_tone(pitch: u8, length: i64, hand: usize) -> Candidate {
        Candidate {
            keyboard_hand: Some(hand),
            ..tone(pitch, length)
        }
    }

    #[test]
    fn written_piano_staves_override_register_without_inventing_extra_hands() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let groups = BTreeMap::from([
            (0, vec![staff_tone(60, 0, 1), staff_tone(72, 0, 1)]),
            (192, vec![staff_tone(70, 0, 0), staff_tone(74, 0, 0)]),
            (384, vec![staff_tone(60, 0, 1), staff_tone(72, 0, 0)]),
        ]);
        let notes = arrange(Instrument::Keyboard, groups, &timing, &[], &mut 0);
        assert_eq!(notes.len(), 4);
        assert!(notes[0].lane >= 2);
        assert!(notes[1].lane < 2);
        assert!(notes[2].lane < 2 && notes[3].lane >= 2);
    }

    #[test]
    fn piano_palette_keeps_repetitions_consistent_and_nearby_pitch_changes_visible() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let pitches = [60, 61, 60, 84, 84, 83, 83, 60, 61, 60];
        for hand in [0, 1] {
            let groups = pitches
                .iter()
                .enumerate()
                .map(|(i, &pitch)| {
                    (
                        i as i64 * 192 + if i >= 7 { 1920 } else { 0 },
                        vec![staff_tone(pitch, 0, hand)],
                    )
                })
                .collect();
            let notes = arrange(Instrument::Keyboard, groups, &timing, &[], &mut 0);
            assert_eq!(notes.len(), pitches.len());
            for i in 1..notes.len() {
                if i == 7 {
                    continue;
                } // New phrase; two keys cannot distinguish every edge of an odd cycle.
                assert_eq!(
                    notes[i].lane == notes[i - 1].lane,
                    pitches[i] == pitches[i - 1]
                );
            }
            assert_eq!(notes[0].lane, notes[7].lane);
            assert_eq!(notes[1].lane, notes[8].lane);
        }
    }

    #[test]
    fn piano_staves_release_independently_and_holds_keep_real_duration_across_tempos() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let notes = arrange(
            Instrument::Keyboard,
            BTreeMap::from([(0, vec![staff_tone(40, 384, 0), staff_tone(72, 96, 1)])]),
            &timing,
            &[],
            &mut 0,
        );
        assert_eq!((notes[0].length, notes[1].length), (384, 96));
        let tempos = [
            BpmChange {
                tick: 0,
                bpm: 120.0,
            },
            BpmChange {
                tick: 192,
                bpm: 240.0,
            },
        ];
        let timing = TimingEngine::new(192, 0.0, &tempos);
        let notes = arrange(
            Instrument::Keyboard,
            BTreeMap::from([(0, vec![staff_tone(60, 288, 1)])]),
            &timing,
            &tempos,
            &mut 0,
        );
        assert_eq!(notes[0].length, 288);
        assert!((timing.hold_duration_unity_compat(0, notes[0].length) - 0.75).abs() < 0.001);
    }

    #[test]
    fn adopting_score_timing_also_adopts_the_pickup_offset() {
        use editor_formats::musicxml::ScoreNote;
        let samples: Vec<_> = (0..32_000)
            .map(|i| 0.2 * (std::f32::consts::TAU * 440.0 * i as f32 / 8_000.0).sin())
            .collect();
        let evidence = StemEvidence::new(&samples, 8_000, false);
        let score = MusicXmlScore {
            part_name: "Piano".into(),
            notes: vec![ScoreNote {
                start: 192,
                end: 384,
                measure: 1,
                sound: ScoreSound::Pitch(69),
                staff: Some(1),
            }],
            tempos: vec![BpmChange {
                tick: 0,
                bpm: 120.0,
            }],
            meters: Vec::new(),
            end_tick: 768,
        };
        let draft = build_draft(
            score,
            &evidence,
            ProjectTiming {
                resolution: 192,
                offset: 0.0,
                bpm_changes: Vec::new(),
            },
            ImportOptions {
                instrument: Instrument::Keyboard,
                offset_ms: 1000,
                use_score_timing: true,
                comparison: ComparisonMode::KeepAttacks,
                drum_sounds: BTreeSet::new(),
                automatic_sync: false,
            },
        );
        assert_eq!(draft.notes[0].tick, 192);
        assert_eq!(draft.adopted_offset, Some(1.0));
    }

    #[test]
    #[ignore = "Set MUSICGAME_GUITAR_SCORE_FIXTURE and MUSICGAME_GUITAR_STEM_FIXTURE to local user files"]
    fn real_correct_guitar_clock_is_not_replaced_with_a_spurious_tempo_map() {
        let file = MusicXmlFile::open(Path::new(
            &std::env::var("MUSICGAME_GUITAR_SCORE_FIXTURE").unwrap(),
        ))
        .unwrap();
        let draft = analyze(
            &file,
            0,
            &ScoreContent::All,
            Path::new(&std::env::var("MUSICGAME_GUITAR_STEM_FIXTURE").unwrap()),
            ProjectTiming {
                resolution: 192,
                offset: 0.0,
                bpm_changes: vec![BpmChange {
                    tick: 0,
                    bpm: 128.0,
                }],
            },
            ImportOptions {
                instrument: Instrument::Guitar,
                offset_ms: 59,
                use_score_timing: true,
                comparison: ComparisonMode::KeepAttacks,
                drum_sounds: BTreeSet::new(),
                automatic_sync: true,
            },
        )
        .unwrap();
        eprintln!("GUITAR SYNC: {:?}", draft.sync);
        assert!(!draft.sync.needs_review && !draft.sync.adjusted);
        assert_eq!(draft.adopted_timing.unwrap().0.len(), 1);
    }

    #[test]
    #[ignore = "Set MUSICGAME_SWEET_CHILD_SCORE and MUSICGAME_SWEET_CHILD_STEM to local user files"]
    fn real_sweet_child_clock_tracks_the_performance_and_rejects_silent_guitar_attacks() {
        let file = MusicXmlFile::open(Path::new(
            &std::env::var("MUSICGAME_SWEET_CHILD_SCORE").unwrap(),
        ))
        .unwrap();
        let draft = analyze(
            &file,
            0,
            &ScoreContent::All,
            Path::new(&std::env::var("MUSICGAME_SWEET_CHILD_STEM").unwrap()),
            ProjectTiming {
                resolution: 192,
                offset: 0.0,
                bpm_changes: vec![BpmChange {
                    tick: 0,
                    bpm: 126.0,
                }],
            },
            ImportOptions {
                instrument: Instrument::Guitar,
                offset_ms: 0,
                use_score_timing: true,
                comparison: ComparisonMode::Balanced,
                drum_sounds: BTreeSet::new(),
                automatic_sync: true,
            },
        )
        .unwrap();
        eprintln!(
            "SWEET CHILD: {:?}; notes={}, silence={}, uncertain={}, offset={:?}",
            draft.sync,
            draft.notes.len(),
            draft.silence,
            draft.pitch_uncertain,
            draft.adopted_offset
        );
        assert!(draft.sync.checked && draft.sync.adjusted && !draft.sync.needs_review);
        assert!(draft.silence > 150);
        let timing = TimingEngine::new(
            192,
            draft.adopted_offset.unwrap(),
            &draft.adopted_timing.as_ref().unwrap().0,
        );
        assert!((timing.tick_to_seconds(0) - 0.48).abs() < 0.15);
        for note in &draft.notes {
            let seconds = timing.tick_to_seconds(note.tick);
            assert!(
                ![(51.0, 72.0), (109.0, 134.7), (186.0, 205.4), (208.0, 214.8)]
                    .iter()
                    .any(|&(a, b)| seconds > a && seconds < b),
                "Una nota sin guitarra permanece en {seconds}s"
            );
        }
        // Independent phrase matches measured against the actual stem, after
        // the intro: the fixed 126 BPM grid is about 0.5--2.0 s early here.
        for (source_seconds, expected_lag) in [(150.0, 0.98), (230.0, 2.14), (262.0, 2.42)] {
            let tick = (source_seconds * 126.0 / 60.0 * 192.0_f32).round() as i64;
            assert!(
                (timing.tick_to_seconds(tick) - source_seconds - expected_lag).abs() < 0.3,
                "Frase en {source_seconds}s: tiempo ajustado {}",
                timing.tick_to_seconds(tick)
            );
        }
        if let Ok(path) = std::env::var("MUSICGAME_SYNC_DRAFT_JSON") {
            std::fs::write(
                path,
                serde_json::to_vec_pretty(&serde_json::json!({
                    "offset": draft.adopted_offset,
                    "tempos": draft.adopted_timing.as_ref().unwrap().0,
                    "meters": draft.adopted_timing.as_ref().unwrap().1,
                    "notes": draft.notes,
                    "silence_rejected": draft.silence,
                }))
                .unwrap(),
            )
            .unwrap();
        }
        if let Ok(path) = std::env::var("MUSICGAME_SYNC_DRAFT_PROJECT") {
            let mut document = ProjectDocument {
                title: "Sweet Child O Mine - guitarra revisada".into(),
                artist: "Guns N Roses".into(),
                audio_file: std::env::var("MUSICGAME_SYNC_SONG_AUDIO").unwrap(),
                offset: draft.adopted_offset.unwrap(),
                bpm_changes: draft.adopted_timing.clone().unwrap().0,
                time_signatures: draft.adopted_timing.unwrap().1,
                ..Default::default()
            };
            document.tracks[0].name = Instrument::Guitar.track_name().into();
            document.tracks[0].notes = draft.notes;
            document.audio_stems = vec![editor_core::document::AudioStemSettings {
                id: "guitar".into(),
                path: std::env::var("MUSICGAME_SWEET_CHILD_STEM").unwrap().into(),
                volume: 1.0,
                muted: true,
                solo: false,
            }];
            let errors: Vec<_> = editor_core::validation::validate_document(&document)
                .into_iter()
                .filter(|d| d.severity == editor_core::validation::DiagnosticSeverity::Error)
                .collect();
            assert!(errors.is_empty(), "{errors:?}");
            let path = Path::new(&path);
            editor_formats::project_format::save_project_file(&document, path).unwrap();
            let reopened = editor_formats::project_format::load_project_file(path).unwrap();
            assert_eq!(reopened.tracks, document.tracks);
            assert_eq!(reopened.bpm_changes, document.bpm_changes);
            assert_eq!(reopened.offset, document.offset);
            let chart = editor_formats::chart_format::serialize_chart(&document);
            let parsed = editor_formats::chart_format::parse_chart(&chart).unwrap();
            assert_eq!(parsed.tracks[0].notes.len(), document.tracks[0].notes.len());
            let exported = TimingEngine::new(parsed.resolution, parsed.offset, &parsed.bpm_changes);
            for (a, b) in document.tracks[0].notes.iter().zip(&parsed.tracks[0].notes) {
                assert_eq!((a.tick, a.lane, a.length), (b.tick, b.lane, b.length));
                assert!(
                    (timing.tick_to_seconds(a.tick) - exported.tick_to_seconds(b.tick)).abs()
                        < 0.01
                );
            }
            std::fs::write(path.with_extension("chart"), chart).unwrap();
        }
    }

    #[test]
    #[ignore = "Set MUSICGAME_SCORE_FIXTURE and MUSICGAME_STEM_FIXTURE to local user files"]
    fn real_piano_import_keeps_staves_and_corrects_the_half_time_intro() {
        let file = MusicXmlFile::open(Path::new(
            &std::env::var("MUSICGAME_SCORE_FIXTURE").unwrap(),
        ))
        .unwrap();
        let score = file.read_part(192, 141.0, 0, &ScoreContent::All).unwrap();
        let expected: BTreeSet<_> = score
            .notes
            .iter()
            .map(|n| (n.start, if n.staff == Some(1) { 1 } else { 0 }))
            .collect();
        let draft = analyze(
            &file,
            0,
            &ScoreContent::All,
            Path::new(&std::env::var("MUSICGAME_STEM_FIXTURE").unwrap()),
            ProjectTiming {
                resolution: 192,
                offset: 0.0,
                bpm_changes: vec![BpmChange {
                    tick: 0,
                    bpm: 141.0,
                }],
            },
            ImportOptions {
                instrument: Instrument::Keyboard,
                offset_ms: 6170,
                use_score_timing: true,
                comparison: ComparisonMode::KeepAttacks,
                drum_sounds: BTreeSet::new(),
                automatic_sync: true,
            },
        )
        .unwrap();
        eprintln!("SYNC: {:?}; notes={}", draft.sync, draft.notes.len());
        assert!(draft.sync.adjusted && !draft.sync.needs_review);
        assert!(draft.sync.fitted_error < draft.sync.original_error * 0.8);
        let actual: BTreeSet<_> = draft
            .notes
            .iter()
            .map(|n| (n.tick, usize::from(n.lane >= 2)))
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(draft.notes.len(), 1250);
        let clock = TimingEngine::new(
            192,
            draft.adopted_offset.unwrap(),
            &draft.adopted_timing.unwrap().0,
        );
        assert!((13.8..15.6).contains(&clock.tick_to_seconds(3840)));
        assert!((60.0..85.0).contains(&clock.bpm_at_tick(15_360)));
        assert!(clock.tick_to_seconds(122_880) > 330.0);
    }
    #[test]
    #[ignore = "Set MUSICGAME_DRUM_SCORE_FIXTURE, MUSICGAME_DRUM_STEM_FIXTURE and MUSICGAME_REFERENCE_FIXTURE to local files"]
    fn real_drums_reject_the_fixed_clock_and_follow_the_verified_piano_clock() {
        let file = MusicXmlFile::open(Path::new(
            &std::env::var("MUSICGAME_DRUM_SCORE_FIXTURE").unwrap(),
        ))
        .unwrap();
        let stem = std::env::var("MUSICGAME_DRUM_STEM_FIXTURE").unwrap();
        let options = || ImportOptions {
            instrument: Instrument::Drums,
            offset_ms: 6170,
            use_score_timing: false,
            comparison: ComparisonMode::KeepAttacks,
            drum_sounds: BTreeSet::from([
                DrumSound::Kick,
                DrumSound::Snare,
                DrumSound::HiHat,
                DrumSound::Tom,
                DrumSound::Other,
            ]),
            automatic_sync: true,
        };
        let fixed = analyze(
            &file,
            0,
            &ScoreContent::All,
            Path::new(&stem),
            ProjectTiming {
                resolution: 192,
                offset: 6.1702127,
                bpm_changes: vec![BpmChange {
                    tick: 0,
                    bpm: 141.0,
                }],
            },
            options(),
        )
        .unwrap();
        eprintln!("DRUM FIXED CLOCK: {:?}", fixed.sync);
        assert!(fixed.sync.checked && fixed.sync.needs_review && !fixed.sync.adjusted);
        let project: ProjectDocument = serde_json::from_slice(
            &std::fs::read(std::env::var("MUSICGAME_REFERENCE_FIXTURE").unwrap()).unwrap(),
        )
        .unwrap();
        let draft = analyze(
            &file,
            0,
            &ScoreContent::All,
            Path::new(&stem),
            (&project).into(),
            options(),
        )
        .unwrap();
        eprintln!(
            "DRUM REFERENCE CLOCK: {:?}; notes={}",
            draft.sync,
            draft.notes.len()
        );
        assert!(draft.sync.adjusted && !draft.sync.needs_review);
        assert!(draft.sync.fitted_error < draft.sync.original_error * 0.5);
        assert!(draft.adopted_timing.is_none() && draft.adopted_offset.is_none());
        assert!(draft.notes.len() > 700 && draft.notes.iter().all(|n| n.length == 0));
        let source = file.read_part(192, 141.0, 0, &ScoreContent::All).unwrap();
        let ticks: BTreeSet<_> = source.notes.iter().map(|n| n.start).collect();
        assert!(draft.notes.iter().all(|n| ticks.contains(&n.tick)));
        if let Ok(path) = std::env::var("MUSICGAME_DRUM_DRAFT_OUTPUT") {
            std::fs::write(
                path,
                serde_json::to_vec_pretty(&serde_json::json!({
                    "notes": draft.notes,
                    "original_error": draft.sync.original_error,
                    "fitted_error": draft.sync.fitted_error,
                    "reduced": draft.reduced,
                }))
                .unwrap(),
            )
            .unwrap();
        }
    }

    use editor_formats::musicxml::ScoreNote;

    fn tone(pitch: u8, length: i64) -> Candidate {
        Candidate {
            sound: ScoreSound::Pitch(pitch),
            length,
            strength: 1.0,
            pitch_confirmed: true,
            on_beat: false,
            keyboard_hand: None,
        }
    }

    #[test]
    fn guitar_repetitions_stay_together_and_pitch_changes_move_lanes() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let pitches = [38, 38, 38, 56, 56, 55, 55, 56, 56, 80, 80, 81, 81];
        let groups = pitches
            .iter()
            .enumerate()
            .map(|(i, &pitch)| (i as i64 * 96, vec![tone(pitch, 0)]))
            .collect();
        let notes = arrange(Instrument::Guitar, groups, &timing, &[], &mut 0);
        assert_eq!(notes.len(), pitches.len());
        for (i, (note, &pitch)) in notes.iter().zip(&pitches).enumerate() {
            assert_eq!(note.tick, i as i64 * 96);
            if i > 0 {
                assert_eq!(note.lane == notes[i - 1].lane, pitch == pitches[i - 1]);
            }
        }
        assert!(notes[5].lane < notes[4].lane);
        assert!(notes[7].lane > notes[6].lane);
        assert_eq!((notes[10].lane, notes[11].lane), (4, 3));
    }

    #[test]
    fn keyboard_syncs_releases_and_bass_holds_leave_space_across_hands() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let mut reduced = 0;
        let keys = arrange(
            Instrument::Keyboard,
            BTreeMap::from([
                (0, vec![tone(55, 384), tone(69, 288)]),
                (192, vec![tone(55, 384)]),
            ]),
            &timing,
            &[],
            &mut reduced,
        );
        assert_eq!(keys.len(), 3);
        assert!(keys[0].lane < 2 && keys[1].lane >= 2);
        assert_eq!(keys[0].length, keys[1].length);
        assert!(keys[0].length > 0 && timing.tick_to_seconds(keys[0].length) <= 0.5 - RELEASE_GAP);

        let bass = arrange(
            Instrument::Bass,
            BTreeMap::from([(0, vec![tone(37, 192)]), (192, vec![tone(49, 192)])]),
            &timing,
            &[],
            &mut reduced,
        );
        assert_ne!(bass[0].lane < 2, bass[1].lane < 2);
        assert!(timing.tick_to_seconds(192 - bass[0].length) >= RELEASE_GAP);
    }

    #[test]
    fn repeated_vocal_pitches_still_alternate_hands() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let groups = (0..12).map(|i| (i * 48, vec![tone(64, 0)])).collect();
        let notes = arrange(Instrument::Vocals, groups, &timing, &[], &mut 0);
        assert_eq!(notes.len(), 12);
        for pair in notes.windows(2) {
            assert_ne!(pair[0].lane < 2, pair[1].lane < 2);
        }
    }

    #[test]
    fn uncertain_pitch_keeps_the_authored_tick_unless_strict_filtering_is_requested() {
        let rate = 8_000;
        let mut samples = vec![0.0; rate * 2];
        for (i, sample) in samples.iter_mut().enumerate().take(rate) {
            *sample = 0.2 * (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin();
        }
        let evidence = StemEvidence::new(&samples, rate as u32, false);
        let run = |comparison| {
            build_draft(
                MusicXmlScore {
                    part_name: "Keys".into(),
                    notes: vec![
                        ScoreNote {
                            start: 120,
                            end: 240,
                            measure: 1,
                            sound: ScoreSound::Pitch(74),
                            staff: None,
                        },
                        ScoreNote {
                            start: 480,
                            end: 576,
                            measure: 2,
                            sound: ScoreSound::Pitch(69),
                            staff: None,
                        },
                    ],
                    tempos: vec![BpmChange {
                        tick: 0,
                        bpm: 120.0,
                    }],
                    meters: Vec::new(),
                    end_tick: 768,
                },
                &evidence,
                ProjectTiming {
                    resolution: 192,
                    offset: 0.0,
                    bpm_changes: Vec::new(),
                },
                ImportOptions {
                    instrument: Instrument::Keyboard,
                    offset_ms: 0,
                    use_score_timing: true,
                    comparison,
                    drum_sounds: BTreeSet::new(),
                    automatic_sync: false,
                },
            )
        };

        let balanced = run(ComparisonMode::Balanced);
        assert_eq!(balanced.score_attacks, 2);
        assert_eq!((balanced.pitch_uncertain, balanced.silence), (1, 1));
        assert_eq!(balanced.affected_measures[&1].uncertain, 1);
        assert_eq!(balanced.affected_measures[&2].dropped, 1);
        assert_eq!(balanced.notes.len(), 1);
        assert_eq!(
            (balanced.notes[0].tick, balanced.notes[0].length),
            (120, 120)
        );

        let strict = run(ComparisonMode::Strict);
        assert_eq!(strict.mismatch, 1);
        assert!(strict.notes.is_empty());

        let preserved = run(ComparisonMode::KeepAttacks);
        assert_eq!(preserved.quiet_retained, 1);
        assert_eq!(preserved.notes.len(), 2);
        assert_eq!(
            (preserved.notes[1].tick, preserved.notes[1].length),
            (480, 0)
        );
    }

    #[test]
    fn keyboard_can_play_semitone_and_octave_pairs_with_two_hands() {
        let timing = TimingEngine::new(192, 0.0, &[]);
        let groups = BTreeMap::from([
            (0, vec![tone(59, 120), tone(60, 120)]),
            (192, vec![tone(48, 120), tone(60, 120)]),
        ]);
        let mut reduced = 0;
        let notes = arrange(Instrument::Keyboard, groups, &timing, &[], &mut reduced);
        assert_eq!(reduced, 0);
        assert_eq!(notes.len(), 4);
        for pair in notes.as_chunks::<2>().0 {
            assert_eq!(pair[0].tick, pair[1].tick);
            assert!(pair[0].lane < 2 && pair[1].lane >= 2);
            assert_eq!((pair[0].length, pair[1].length), (120, 120));
        }
    }
}
