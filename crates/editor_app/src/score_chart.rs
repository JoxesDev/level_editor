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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

#[derive(Clone)]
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

pub struct ImportOptions {
    pub instrument: Instrument,
    pub offset_ms: i32,
    pub use_score_timing: bool,
    pub comparison: ComparisonMode,
    pub drum_sounds: BTreeSet<DrumSound>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
}

#[derive(Default)]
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
    Ok(build_draft(score, &evidence, project, options))
}

fn build_draft(
    score: MusicXmlScore,
    evidence: &StemEvidence<'_>,
    project: ProjectTiming,
    options: ImportOptions,
) -> Draft {
    let instrument = options.instrument;
    let offset = options.offset_ms as f32 / 1000.0;
    let source_timing = TimingEngine::new(project.resolution, offset, &score.tempos);
    let target_bpms = if options.use_score_timing {
        &score.tempos
    } else {
        &project.bpm_changes
    };
    let target_timing = TimingEngine::new(project.resolution, project.offset, target_bpms);
    let same_timing = options.use_score_timing && offset == project.offset;
    let mut draft = Draft {
        part_name: score.part_name,
        instrument,
        notes: Vec::new(),
        adopted_timing: None,
        score_bpm: source_timing.bpm_at_tick(0),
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
            let end_tick = if same_timing && audible_end == end {
                note.end
            } else {
                target_timing.seconds_to_tick(audible_end)
            };
            end_tick.saturating_sub(tick)
        } else {
            0
        };
        candidates.entry(tick).or_default().push(Candidate {
            sound: note.sound,
            length,
            strength,
            pitch_confirmed,
            on_beat: note.start.rem_euclid(i64::from(project.resolution)) == 0,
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
        draft.adopted_timing = Some((score.tempos, score.meters));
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

fn arrange(
    instrument: Instrument,
    groups: BTreeMap<i64, Vec<Candidate>>,
    timing: &TimingEngine,
    target_bpms: &[BpmChange],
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
        let second = if instrument == Instrument::Vocals {
            None
        } else {
            notes
                .into_iter()
                .skip(1)
                .find(|note| note.sound != first.sound)
        };
        let now = timing.tick_to_seconds(tick);
        let base = preferred_lane(first, pitch_range);
        let mut lanes = Vec::with_capacity(2);
        if instrument == Instrument::Vocals {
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
        assigned.push((tick, lanes));
    }

    let mut result = Vec::new();
    let mut next_by_hand = [None, None];
    let mut next_attack = None;
    let mut tempos: Vec<_> = target_bpms.iter().map(|tempo| tempo.tick).collect();
    tempos.sort_unstable();
    for (tick, lanes) in assigned.into_iter().rev() {
        let next_tempo = tempos
            .get(tempos.partition_point(|change| *change <= tick))
            .copied();
        let future_lanes = next_by_hand;
        let bound = |lane: u32, length: i64| -> i64 {
            let hand = usize::from(lane >= 2);
            let next_tick = if instrument == Instrument::Bass {
                next_attack
            } else {
                future_lanes[hand]
            };
            let mut end = tick.saturating_add(length);
            if let Some(next) = next_tick {
                let gap_start = timing.tick_to_seconds(next) - RELEASE_GAP;
                let mut cap = timing.seconds_to_tick(gap_start);
                if cap > 0 && timing.tick_to_seconds(cap) > gap_start {
                    cap -= 1;
                }
                end = end.min(cap);
            }
            // The game uses the tempo at the start of a hold to time its release.
            if let Some(change) = next_tempo {
                end = end.min(change);
            }
            let length = (end - tick).max(0);
            if timing.hold_duration_unity_compat(tick, length) >= MIN_HOLD {
                length
            } else {
                0
            }
        };
        let shared_length = (instrument == Instrument::Keyboard && lanes.len() == 2).then(|| {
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
    use editor_formats::musicxml::ScoreNote;

    fn tone(pitch: u8, length: i64) -> Candidate {
        Candidate {
            sound: ScoreSound::Pitch(pitch),
            length,
            strength: 1.0,
            pitch_confirmed: true,
            on_beat: false,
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
                        },
                        ScoreNote {
                            start: 480,
                            end: 576,
                            measure: 2,
                            sound: ScoreSound::Pitch(69),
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
        for pair in notes.chunks_exact(2) {
            assert_eq!(pair[0].tick, pair[1].tick);
            assert!(pair[0].lane < 2 && pair[1].lane >= 2);
            assert_eq!((pair[0].length, pair[1].length), (120, 120));
        }
    }
}
