//! Musical editing operations shared by both native note canvases.
use crate::document::Note;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, Default)]
pub struct NoteClipboard {
    /// Notes are relative to the first onset, with fresh identities on paste.
    pub notes: Vec<Note>,
    pub span: i64,
    pub resolution: u32,
}

impl NoteClipboard {
    pub fn copy(notes: &[Note], selection: &HashSet<Uuid>, resolution: u32) -> Self {
        let mut chosen: Vec<_> = notes
            .iter()
            .filter(|n| selection.contains(&n.id))
            .cloned()
            .collect();
        let Some(first) = chosen.iter().map(|n| n.tick).min() else {
            return Self::default();
        };
        let end = chosen
            .iter()
            .map(|n| n.tick.saturating_add(n.length.max(1)))
            .max()
            .unwrap_or(first);
        for note in &mut chosen {
            note.tick = note.tick.saturating_sub(first);
        }
        Self {
            notes: chosen,
            span: end.saturating_sub(first),
            resolution: resolution.max(1),
        }
    }

    /// Pasting replaces occupied cells instead of stacking invisible duplicates.
    pub fn paste(&self, notes: &[Note], tick: i64, resolution: u32) -> (Vec<Note>, HashSet<Uuid>) {
        let ratio = resolution.max(1) as f64 / self.resolution.max(1) as f64;
        let mut result = notes.to_vec();
        let mut ids = HashSet::new();
        for source in &self.notes {
            let mut note = source.clone();
            note.id = Uuid::new_v4();
            note.tick = tick
                .max(0)
                .saturating_add((source.tick as f64 * ratio).round() as i64);
            note.length = (source.length as f64 * ratio).round().max(0.0) as i64;
            result.retain(|n| {
                let keep = n.tick != note.tick || n.lane != note.lane;
                if !keep {
                    ids.remove(&n.id);
                }
                keep
            });
            ids.insert(note.id);
            result.push(note);
        }
        result.sort_by_key(|n| (n.tick, n.lane));
        (result, ids)
    }
}

pub fn snap_tick(tick: i64, step: i64) -> i64 {
    let step = step.max(1);
    (tick.max(0).saturating_add(step / 2) / step).saturating_mul(step)
}

/// Preserve the longest sustain when clamping, mirroring or quantizing collides.
pub fn deduplicate(notes: Vec<Note>) -> Vec<Note> {
    let mut cells: BTreeMap<(i64, u32), Note> = BTreeMap::new();
    for note in notes {
        let key = (note.tick, note.lane);
        match cells.get_mut(&key) {
            Some(previous) if note.length > previous.length => *previous = note,
            Some(_) => {}
            None => {
                cells.insert(key, note);
            }
        }
    }
    cells.into_values().collect()
}

pub fn transform(
    notes: &[Note],
    selection: &HashSet<Uuid>,
    all: bool,
    mut edit: impl FnMut(&mut Note),
) -> Vec<Note> {
    deduplicate(
        notes
            .iter()
            .cloned()
            .map(|mut note| {
                if all || selection.is_empty() || selection.contains(&note.id) {
                    edit(&mut note);
                }
                note.tick = note.tick.max(0);
                note.length = note.length.max(0);
                note
            })
            .collect(),
    )
}

/// Move a selected phrase without collapsing intervals at the left edge.
pub fn move_group(notes: &[Note], selection: &HashSet<Uuid>, ticks: i64, lanes: i32) -> Vec<Note> {
    let chosen: Vec<_> = notes.iter().filter(|n| selection.contains(&n.id)).collect();
    let Some(min_tick) = chosen.iter().map(|n| n.tick).min() else {
        return notes.to_vec();
    };
    let max_tick = chosen
        .iter()
        .map(|n| n.end_tick().max(n.tick))
        .max()
        .unwrap_or(0);
    let min_lane = chosen
        .iter()
        .map(|n| playable_lane(n.lane) as i32)
        .min()
        .unwrap_or(0);
    let max_lane = chosen
        .iter()
        .map(|n| playable_lane(n.lane) as i32)
        .max()
        .unwrap_or(4);
    let ticks = ticks
        .max(min_tick.saturating_neg())
        .min(i64::MAX - max_tick.max(0));
    let lanes = lanes.clamp(-min_lane, 4 - max_lane);
    if ticks == 0 && lanes == 0 {
        return notes.to_vec();
    }
    transform(notes, selection, false, |n| {
        n.tick = n.tick.saturating_add(ticks);
        if lanes != 0 {
            n.lane = (playable_lane(n.lane) as i32 + lanes) as u32;
        }
    })
}

pub fn playable_lane(lane: u32) -> u32 {
    if lane == 7 {
        0
    } else {
        lane.min(4)
    }
}

pub const INSTRUMENTS: [(&str, &str); 6] = [
    ("Single", "Guitarra"),
    ("DoubleGuitar", "Guitarra rítmica"),
    ("Bass", "Bajo"),
    ("Drums", "Batería"),
    ("Keyboard", "Teclado"),
    ("Vocals", "Voces"),
];
pub const DIFFICULTIES: [&str; 4] = ["Expert", "Hard", "Medium", "Easy"];

pub fn track_parts(name: &str) -> (&'static str, &'static str) {
    let difficulty = DIFFICULTIES
        .iter()
        .copied()
        .find(|d| name.starts_with(d))
        .unwrap_or("Expert");
    let suffix = name.strip_prefix(difficulty).unwrap_or(name);
    let instrument = match suffix {
        "Single" | "Guitar" | "Lead" | "" => "Single",
        "DoubleGuitar" | "Rhythm" | "Coop" => "DoubleGuitar",
        "Bass" | "DoubleBass" | "DoubleBassGuitar" => "Bass",
        "Drum" | "Drums" => "Drums",
        "Vocals" => "Vocals",
        _ => "Keyboard",
    };
    (difficulty, instrument)
}

pub fn track_matches(name: &str, difficulty: &str, instrument: &str) -> bool {
    let Some(suffix) = name.strip_prefix(difficulty) else {
        return instrument == "Vocals" && name == "Vocals";
    };
    match instrument {
        "Single" => matches!(suffix, "Single" | "Guitar" | "Lead" | ""),
        "DoubleGuitar" => matches!(suffix, "DoubleGuitar" | "Rhythm" | "Coop"),
        "Bass" => matches!(suffix, "Bass" | "DoubleBass" | "DoubleBassGuitar"),
        "Drums" => matches!(suffix, "Drums" | "Drum"),
        "Keyboard" => matches!(suffix, "Keyboard" | "Keys"),
        "Vocals" => suffix == "Vocals",
        _ => false,
    }
}

pub const DEFAULT_DIFFICULTY_PERCENTS: [u32; 3] = [75, 50, 20];

fn splitmix64(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn note_priority(note: &Note, is_primary: bool, resolution: i64) -> (u8, u8, u8, u64) {
    let measure = resolution.saturating_mul(4).max(1);
    let half = (resolution / 2).max(1);
    let quarter = (resolution / 4).max(1);
    let grid_rank = if note.tick % measure == 0 {
        4
    } else if note.tick % resolution == 0 {
        3
    } else if note.tick % half == 0 {
        2
    } else if note.tick % quarter == 0 {
        1
    } else {
        0
    };
    let hash = splitmix64(
        (note.tick as u64) ^ (note.lane as u64).wrapping_mul(0x9e3779b97f4a7c15),
    );
    (
        u8::from(is_primary),
        grid_rank,
        u8::from(note.length > 0),
        hash,
    )
}

/// Stable percentage-based difficulty generation from the full source note pool.
/// Keeps `round(total * retention / 100)` notes across all lanes without lane clamping,
/// spread evenly across the song while prioritizing beats, holds, and chord roots.
pub fn generate_difficulty(
    source: &[Note],
    _difficulty: &str,
    retention: u32,
    resolution: u32,
) -> Vec<Note> {
    let resolution = resolution.max(1) as i64;
    let mut pool = deduplicate(
        source
            .iter()
            .filter(|n| n.lane <= 4 || n.lane == 7)
            .map(|n| {
                let mut note = n.clone();
                note.lane = playable_lane(note.lane);
                note
            })
            .collect(),
    );
    pool.sort_by_key(|n| (n.tick, n.lane));

    let total = pool.len();
    let retention = retention.min(100) as usize;
    if total == 0 || retention == 0 {
        return Vec::new();
    }

    let target = if retention >= 100 {
        total
    } else {
        ((total * retention) + 50) / 100
    }
    .clamp(1, total);

    if target >= total {
        return pool
            .into_iter()
            .map(|mut note| {
                note.id = Uuid::new_v4();
                note
            })
            .collect();
    }

    let mut is_primary = vec![false; total];
    let mut idx = 0;
    let mut onset_index = 0usize;
    while idx < total {
        let tick = pool[idx].tick;
        let mut end = idx + 1;
        while end < total && pool[end].tick == tick {
            end += 1;
        }
        let chord_len = end - idx;
        is_primary[idx + (onset_index % chord_len)] = true;
        onset_index += 1;
        idx = end;
    }

    let priorities: Vec<_> = pool
        .iter()
        .enumerate()
        .map(|(i, n)| note_priority(n, is_primary[i], resolution))
        .collect();

    let keep = if target * 2 <= total {
        let mut flags = vec![false; total];
        for i in 0..target {
            let start = (i * total) / target;
            let end = ((i + 1) * total) / target;
            let best = (start..end)
                .max_by_key(|&j| priorities[j])
                .unwrap_or(start);
            flags[best] = true;
        }
        flags
    } else {
        let drop_count = total - target;
        let mut flags = vec![true; total];
        for i in 0..drop_count {
            let start = (i * total) / drop_count;
            let end = ((i + 1) * total) / drop_count;
            let worst = (start..end)
                .min_by_key(|&j| priorities[j])
                .unwrap_or(start);
            flags[worst] = false;
        }
        flags
    };

    pool.into_iter()
        .enumerate()
        .filter(|(i, _)| keep[*i])
        .map(|(_, mut note)| {
            note.id = Uuid::new_v4();
            note
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_scales_ppq_replaces_cells_and_never_reuses_identity() {
        let source = vec![Note::new_hold(192, 1, 96), Note::new_tap(288, 2)];
        let selection = source.iter().map(|n| n.id).collect();
        let clip = NoteClipboard::copy(&source, &selection, 192);
        let existing = vec![Note::new_tap(384, 1), Note::new_tap(900, 4)];
        let (result, ids) = clip.paste(&existing, 384, 384);
        assert_eq!(
            result
                .iter()
                .map(|n| (n.tick, n.lane, n.length))
                .collect::<Vec<_>>(),
            vec![(384, 1, 192), (576, 2, 0), (900, 4, 0)]
        );
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|id| !selection.contains(id)));
    }

    #[test]
    fn moving_a_phrase_preserves_relative_time_and_lanes_at_edges() {
        let source = vec![Note::new_tap(48, 1), Note::new_tap(96, 3)];
        let selection = source.iter().map(|n| n.id).collect();
        let moved = move_group(&source, &selection, -200, 4);
        assert_eq!(
            moved.iter().map(|n| (n.tick, n.lane)).collect::<Vec<_>>(),
            vec![(0, 2), (48, 4)]
        );
    }

    #[test]
    fn quantize_collision_preserves_longest_hold() {
        let source = vec![Note::new_tap(188, 1), Note::new_hold(195, 1, 400)];
        let result = transform(&source, &HashSet::new(), true, |n| {
            n.tick = snap_tick(n.tick, 48)
        });
        assert_eq!(result.len(), 1);
        assert_eq!((result[0].tick, result[0].length), (192, 400));
    }

    #[test]
    fn percentage_generation_matches_exact_totals_across_all_lanes() {
        let source: Vec<_> = (0..100)
            .map(|i| {
                let lane = (i % 5) as u32;
                let tick = i * 48;
                if i % 4 == 0 {
                    Note::new_hold(tick, lane, 96)
                } else {
                    Note::new_tap(tick, lane)
                }
            })
            .collect();

        let hard = generate_difficulty(&source, "Hard", 75, 192);
        let medium = generate_difficulty(&source, "Medium", 50, 192);
        let easy = generate_difficulty(&source, "Easy", 20, 192);

        assert_eq!(hard.len(), 75);
        assert_eq!(medium.len(), 50);
        assert_eq!(easy.len(), 20);
        // Lanes 3 and 4 survive on Easy and Medium without lane clamping.
        assert!(easy.iter().any(|n| n.lane >= 3));
        assert!(medium.iter().any(|n| n.lane == 4));
        assert!(easy.iter().all(|n| n.lane <= 4));
        // Deterministic across runs.
        let again: Vec<_> = generate_difficulty(&source, "Medium", 50, 192)
            .iter()
            .map(|n| (n.tick, n.lane, n.length))
            .collect();
        let first: Vec<_> = medium.iter().map(|n| (n.tick, n.lane, n.length)).collect();
        assert_eq!(first, again);
        // Edge percentages.
        assert_eq!(generate_difficulty(&source, "Easy", 0, 192).len(), 0);
        assert_eq!(generate_difficulty(&source, "Hard", 100, 192).len(), 100);
    }

    #[test]
    fn aliases_do_not_capture_custom_tracks() {
        assert!(track_matches("ExpertGuitar", "Expert", "Single"));
        assert!(track_matches("HardDoubleBass", "Hard", "Bass"));
        assert!(track_matches("MediumKeys", "Medium", "Keyboard"));
        assert!(!track_matches("Track_1", "Expert", "Keyboard"));
    }
}
