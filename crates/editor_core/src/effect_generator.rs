//! Native, deterministic arrangement of the game's chart effects.
//! A plan is a draft: callers decide when to apply it as one history command.
use crate::document::{ChartEvent, ProjectDocument};
use crate::effects::{parse_event_string, EffectCategory};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectPreset {
    Balanced,
    Energetic,
    Edm,
    Rock,
    Atmospheric,
}
impl EffectPreset {
    pub const ALL: [Self; 5] = [
        Self::Balanced,
        Self::Energetic,
        Self::Edm,
        Self::Rock,
        Self::Atmospheric,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Equilibrado",
            Self::Energetic => "Energético",
            Self::Edm => "EDM / Drops",
            Self::Rock => "Rock / Metal",
            Self::Atmospheric => "Atmosférico",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectIntensity {
    Low,
    Medium,
    High,
    Extreme,
}
impl EffectIntensity {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Extreme];
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Baja",
            Self::Medium => "Media",
            Self::High => "Alta",
            Self::Extreme => "Extrema",
        }
    }
    fn measure_spacing(self) -> i64 {
        match self {
            Self::Low => 8,
            Self::Medium => 4,
            Self::High => 2,
            Self::Extreme => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectPalette {
    Cyberpunk,
    Synthwave,
    Inferno,
    NeonCyan,
    Emerald,
}
impl EffectPalette {
    pub const ALL: [Self; 5] = [
        Self::Cyberpunk,
        Self::Synthwave,
        Self::Inferno,
        Self::NeonCyan,
        Self::Emerald,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Cyberpunk => "Cyberpunk",
            Self::Synthwave => "Synthwave",
            Self::Inferno => "Infierno",
            Self::NeonCyan => "Cian neón",
            Self::Emerald => "Esmeralda",
        }
    }
    fn colors(self) -> [&'static str; 6] {
        match self {
            Self::Cyberpunk => [
                "#00C8FF", "#9333EA", "#F43F5E", "#F59E0B", "#06B6D4", "#3B82F6",
            ],
            Self::Synthwave => [
                "#8B5CF6", "#EC4899", "#F43F5E", "#A855F7", "#3B82F6", "#6366F1",
            ],
            Self::Inferno => [
                "#EA580C", "#DC2626", "#F97316", "#EF4444", "#7C2D12", "#9A3412",
            ],
            Self::NeonCyan => [
                "#00C8FF", "#0284C7", "#38BDF8", "#00E5FF", "#0369A1", "#0284C7",
            ],
            Self::Emerald => [
                "#10B981", "#059669", "#34D399", "#14B8A6", "#047857", "#10B981",
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectGenerationOptions {
    pub preset: EffectPreset,
    pub intensity: EffectIntensity,
    pub palette: EffectPalette,
    pub seed: u64,
    /// None analyses every instrument. An explicitly empty selection is an error.
    pub track_indices: Option<Vec<usize>>,
    pub replace_existing: bool,
    pub generate_sections_if_missing: bool,
    pub add_chords_shake: bool,
    pub add_flashes_on_downbeats: bool,
    pub add_particle_bursts: bool,
    pub add_dynamic_theme_colors: bool,
    pub add_rain_on_mellow_sections: bool,
}
impl Default for EffectGenerationOptions {
    fn default() -> Self {
        Self {
            preset: EffectPreset::Balanced,
            intensity: EffectIntensity::Medium,
            palette: EffectPalette::Cyberpunk,
            seed: 2026,
            track_indices: None,
            replace_existing: true,
            generate_sections_if_missing: true,
            add_chords_shake: true,
            add_flashes_on_downbeats: true,
            add_particle_bursts: true,
            add_dynamic_theme_colors: true,
            add_rain_on_mellow_sections: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EffectPlan {
    pub document_id: Uuid,
    pub revision: u64,
    pub added: Vec<ChartEvent>,
    pub removed: Vec<ChartEvent>,
    pub notes_analysed: usize,
    pub tracks_analysed: usize,
    pub end_tick: i64,
}

pub fn is_visual_effect(name: &str) -> bool {
    matches!(
        parse_event_string(name),
        EffectCategory::Background(_) | EffectCategory::Element(_) | EffectCategory::Legacy(_)
    )
}

pub fn is_palette_event(name: &str) -> bool {
    is_visual_effect(name) || matches!(parse_event_string(name), EffectCategory::Section(_))
}

/// Returns additions and removals without changing the source song or its IDs.
/// Unknown events, vocal markers and existing sections are always retained.
pub fn generate_effects(
    doc: &ProjectDocument,
    opts: &EffectGenerationOptions,
) -> Result<EffectPlan, String> {
    let tracks: BTreeSet<usize> = opts
        .track_indices
        .clone()
        .unwrap_or_else(|| (0..doc.tracks.len()).collect())
        .into_iter()
        .collect();
    if tracks.is_empty() {
        return Err("Selecciona al menos una pista para analizar.".into());
    }
    if tracks.iter().any(|&i| i >= doc.tracks.len()) {
        return Err("La selección contiene una pista que ya no existe.".into());
    }
    let resolution = i64::from(doc.resolution.max(1));
    let measure = resolution * 4;
    let mut density = BTreeMap::<i64, usize>::new();
    let mut end_tick = 0;
    let mut notes_analysed = 0;
    for &index in &tracks {
        for note in &doc.tracks[index].notes {
            if note.tick < 0 {
                continue;
            }
            *density.entry(note.tick).or_default() += 1;
            end_tick = end_tick.max(note.tick.saturating_add(note.length.max(0)));
            notes_analysed += 1;
        }
    }
    end_tick = if end_tick == 0 {
        measure * 64
    } else {
        end_tick.max(measure)
    };
    if end_tick / measure > 100_000 || notes_analysed > 2_000_000 {
        return Err("La canción es demasiado extensa para generar efectos de una sola vez.".into());
    }
    let removed: Vec<_> = doc
        .events
        .iter()
        .filter(|e| opts.replace_existing && is_visual_effect(&e.event_name))
        .cloned()
        .collect();
    let removed_ids: HashSet<_> = removed.iter().map(|e| e.id).collect();
    let mut existing_keys: HashSet<_> = doc
        .events
        .iter()
        .filter(|e| !removed_ids.contains(&e.id))
        .map(|e| (e.tick, e.event_name.clone()))
        .collect();
    let mut additions = BTreeMap::<(i64, String), ChartEvent>::new();
    let mut push = |tick: i64, name: String| {
        if tick < 0 || tick > end_tick || !existing_keys.insert((tick, name.clone())) {
            return;
        }
        additions.insert((tick, name.clone()), ChartEvent::new(tick, name));
    };
    let mut sections: Vec<(i64, String)> = doc
        .events
        .iter()
        .filter_map(|e| match parse_event_string(&e.event_name) {
            EffectCategory::Section(name) if e.tick >= 0 && e.tick <= end_tick => {
                Some((e.tick, name))
            }
            _ => None,
        })
        .collect();
    if sections.is_empty() && opts.generate_sections_if_missing {
        let measures = (end_tick + measure - 1) / measure;
        let structure = [
            (0, "Intro"),
            (12, "Verse 1"),
            (30, "Chorus 1"),
            (48, "Verse 2"),
            (62, "Chorus 2"),
            (76, "Solo"),
            (90, "Outro"),
        ];
        let mut occupied = HashSet::new();
        for (percent, name) in structure {
            let tick = (measures * percent / 100) * measure;
            if occupied.insert(tick) && tick <= end_tick {
                push(tick, format!("section {name}"));
                sections.push((tick, name.to_owned()));
            }
        }
    }
    sections.sort_by_key(|s| s.0);
    let colors = opts.palette.colors();
    let mut rain_active = false;
    for (tick, name) in &sections {
        let lower = name.to_lowercase();
        let kind = if lower.contains("intro") {
            0
        } else if lower.contains("chorus")
            || lower.contains("drop")
            || lower.contains("estribillo")
            || lower.contains("coro")
        {
            2
        } else if lower.contains("solo") || lower.contains("guitar") {
            3
        } else if lower.contains("bridge") || lower.contains("puente") {
            4
        } else if lower.contains("outro") || lower.contains("final") {
            5
        } else {
            1
        };
        if opts.add_dynamic_theme_colors {
            push(*tick, format!("bg.color={}", colors[kind]));
        }
        if rain_active && kind != 4 {
            push(*tick, "bg.rain.stop".into());
            rain_active = false;
        }
        match kind {
            0 => {
                if opts.add_particle_bursts {
                    push(*tick, "bg.particles.burst".into());
                }
            }
            2 => {
                if opts.add_flashes_on_downbeats {
                    push(*tick, "bg.flash".into());
                }
                if opts.add_particle_bursts {
                    push(*tick, "bg.particles.burst".into());
                }
                push(*tick, "bg.zoom".into());
                if opts.preset == EffectPreset::Edm && *tick >= measure * 2 {
                    push(*tick - measure * 2, "bg.strobe".into());
                }
            }
            3 => {
                if opts.add_chords_shake {
                    push(*tick, "bg.shake".into());
                }
                if opts.add_particle_bursts {
                    push(*tick, "bg.particles.burst".into());
                }
                push(*tick, "el.spin".into());
            }
            4 if opts.add_rain_on_mellow_sections => {
                push(*tick, "bg.rain.start".into());
                rain_active = true;
            }
            _ => push(*tick, "el.pulse".into()),
        }
    }
    if rain_active {
        push(end_tick, "bg.rain.stop".into());
    }
    let spacing = measure * opts.intensity.measure_spacing();
    let mut rng = opts.seed ^ 0x9E37_79B9_7F4A_7C15;
    for tick in (0..=end_tick).step_by(spacing as usize) {
        push(tick, "el.pulse".into());
        if opts.add_flashes_on_downbeats
            && tick > 0
            && tick
                % (measure
                    * if opts.intensity == EffectIntensity::Extreme {
                        2
                    } else {
                        8
                    })
                == 0
        {
            push(tick, "bg.flash".into());
        }
        // Presets affect actual events, rather than only changing their labels.
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        match opts.preset {
            EffectPreset::Energetic => {
                if opts.add_particle_bursts {
                    push(tick, "bg.particles.burst".into());
                }
                if opts.add_flashes_on_downbeats && !rng.is_multiple_of(3) {
                    push(tick, "el.flash".into());
                }
            }
            EffectPreset::Edm => {
                if rng.is_multiple_of(2) {
                    push(tick, "bg.zoom".into());
                }
            }
            EffectPreset::Rock => {
                if opts.add_chords_shake {
                    push(tick, "bg.shake".into());
                }
                if rng.is_multiple_of(2) {
                    push(tick, "el.spin".into());
                }
            }
            _ => {}
        }
    }
    if opts.add_chords_shake {
        let threshold = if opts.intensity == EffectIntensity::Low {
            3
        } else {
            2
        };
        for (tick, count) in density {
            if count >= threshold && tick % (resolution * 2) == 0 {
                push(tick, "bg.shake".into());
            }
        }
    }
    if opts.preset == EffectPreset::Atmospheric && opts.add_rain_on_mellow_sections {
        // Short arrangements still have a valid, ordered start and stop pair.
        push((measure * 2).min(end_tick / 2), "bg.rain.start".into());
        push(end_tick, "bg.rain.stop".into());
    }
    Ok(EffectPlan {
        document_id: doc.id,
        revision: doc.revision,
        added: additions.into_values().collect(),
        removed,
        notes_analysed,
        tracks_analysed: tracks.len(),
        end_tick,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Command, HistoryManager};
    use crate::document::{Note, Track};
    fn fixture() -> ProjectDocument {
        let mut doc = ProjectDocument {
            events: vec![
                ChartEvent::new(0, "section Intro"),
                ChartEvent::new(1920, "section Chorus"),
                ChartEvent::new(0, "lyric Hola"),
                ChartEvent::new(0, "phrase_start"),
                ChartEvent::new(100, "custom event"),
                ChartEvent::new(384, "bg.flash"),
            ],
            ..Default::default()
        };
        doc.tracks[0].notes = (0..=64).map(|i| Note::new_tap(i * 192, 0)).collect();
        doc.tracks.push(Track::new("Bass"));
        doc.tracks[1].notes.push(Note::new_tap(384, 1));
        doc
    }
    fn keys(plan: &EffectPlan) -> Vec<(i64, String)> {
        plan.added
            .iter()
            .map(|e| (e.tick, e.event_name.clone()))
            .collect()
    }
    #[test]
    fn draft_is_non_destructive_and_repeatable_then_applies_as_one_undo() {
        let mut doc = fixture();
        let original = doc.clone();
        let opts = EffectGenerationOptions::default();
        let plan = generate_effects(&doc, &opts).unwrap();
        assert_eq!(doc, original);
        assert_eq!(keys(&plan), keys(&generate_effects(&doc, &opts).unwrap()));
        assert_eq!(plan.removed.len(), 1);
        assert!(plan.removed.iter().all(|e| is_visual_effect(&e.event_name)));
        let mut history = HistoryManager::new();
        history.execute(
            Command::Batch(vec![
                Command::DeleteEvents {
                    events: plan.removed,
                },
                Command::AddEvents { events: plan.added },
            ]),
            &mut doc,
        );
        for preserved in original
            .events
            .iter()
            .filter(|e| !is_visual_effect(&e.event_name))
        {
            assert!(doc.events.contains(preserved));
        }
        assert!(history.undo(&mut doc));
        let mut restored = doc.events.clone();
        let mut expected = original.events.clone();
        restored.sort_by_key(|e| e.id);
        expected.sort_by_key(|e| e.id);
        assert_eq!(restored, expected);
        assert!(!history.can_undo());
    }
    #[test]
    fn track_selection_controls_chord_analysis_and_invalid_selection_fails() {
        let doc = fixture();
        let mut opts = EffectGenerationOptions::default();
        assert!(keys(&generate_effects(&doc, &opts).unwrap()).contains(&(384, "bg.shake".into())));
        opts.track_indices = Some(vec![0]);
        assert!(!keys(&generate_effects(&doc, &opts).unwrap()).contains(&(384, "bg.shake".into())));
        opts.track_indices = Some(vec![]);
        assert!(generate_effects(&doc, &opts).is_err());
        opts.track_indices = Some(vec![999]);
        assert!(generate_effects(&doc, &opts).is_err());
    }
    #[test]
    fn controls_change_results_and_disabled_effects_stay_disabled() {
        let doc = fixture();
        let mut opts = EffectGenerationOptions::default();
        let balanced = keys(&generate_effects(&doc, &opts).unwrap());
        for preset in [
            EffectPreset::Energetic,
            EffectPreset::Edm,
            EffectPreset::Rock,
            EffectPreset::Atmospheric,
        ] {
            opts.preset = preset;
            assert_ne!(balanced, keys(&generate_effects(&doc, &opts).unwrap()));
        }
        opts.preset = EffectPreset::Energetic;
        opts.add_chords_shake = false;
        opts.add_flashes_on_downbeats = false;
        opts.add_particle_bursts = false;
        opts.add_dynamic_theme_colors = false;
        opts.add_rain_on_mellow_sections = false;
        for (_, name) in keys(&generate_effects(&doc, &opts).unwrap()) {
            assert!(
                !name.contains("flash")
                    && !name.contains("shake")
                    && !name.contains("particles")
                    && !name.contains("color=")
                    && !name.contains("rain")
            );
        }
    }
    #[test]
    fn short_atmospheric_arrangements_have_no_negative_ticks_or_duplicates() {
        let mut doc = fixture();
        doc.events.clear();
        doc.tracks.truncate(1);
        doc.tracks[0].notes = vec![Note::new_tap(96, 0)];
        let opts = EffectGenerationOptions {
            preset: EffectPreset::Atmospheric,
            ..Default::default()
        };
        let plan = generate_effects(&doc, &opts).unwrap();
        assert!(plan
            .added
            .iter()
            .all(|e| e.tick >= 0 && e.tick <= plan.end_tick));
        assert_eq!(
            keys(&plan).iter().collect::<HashSet<_>>().len(),
            plan.added.len()
        );
        let rain: Vec<_> = plan
            .added
            .iter()
            .filter(|e| e.event_name.starts_with("bg.rain."))
            .collect();
        assert_eq!(rain.len(), 2);
        assert!(rain[0].tick < rain[1].tick);
    }
}
