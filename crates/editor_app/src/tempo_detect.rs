//! Tempo detection panel: analyse a stem, review the sections, then apply.
use crate::app_state::AppState;
use crate::theme::{COLOR_ACCENT_TEAL, COLOR_ERROR, COLOR_TEXT_MUTED, COLOR_WARNING};
use editor_audio::decode_audio_file;
use editor_audio::tempo::{detect_tempo, TempoDetection, TempoSensitivity};
use editor_core::commands::Command;
use editor_core::document::{BpmChange, ProjectDocument};
use editor_timing::meter::active_signature;
use editor_timing::TimingEngine;
use egui::{RichText, Ui};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::work::{Running, Work};

#[derive(Serialize, Deserialize)]
pub struct TempoWork {
    path: PathBuf,
    sensitivity: TempoSensitivity,
    expected: Option<f32>,
}

impl Work for TempoWork {
    const NAME: &'static str = "tempo";
    type Output = TempoDetection;

    fn files(&self) -> Vec<PathBuf> {
        vec![self.path.clone()]
    }

    fn run(self) -> Result<TempoDetection, String> {
        let audio = decode_audio_file(&self.path).map_err(|error| error.to_string())?;
        detect_tempo(
            &audio.mono_samples,
            audio.sample_rate,
            self.sensitivity,
            self.expected,
        )
    }
}

#[derive(Clone)]
pub struct TempoDetectState {
    /// `None` picks the most complete audio available.
    stem: Option<String>,
    sensitivity: TempoSensitivity,
    use_expected: bool,
    expected_bpm: f32,
    keep_notes: bool,
    running: Option<Arc<Running<TempoWork>>>,
    result: Option<Arc<TempoDetection>>,
    error: Option<String>,
    adjust: Adjustment,
}

/// Corrections for what audio alone cannot settle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Adjustment {
    /// Quarter notes per detected beat.
    scale: f64,
    /// Moves the measure start, in quarter notes.
    shift: i32,
}

impl Default for Adjustment {
    fn default() -> Self {
        Self {
            scale: 1.0,
            shift: 0,
        }
    }
}

impl Default for TempoDetectState {
    fn default() -> Self {
        Self {
            stem: None,
            sensitivity: TempoSensitivity::Medium,
            use_expected: false,
            expected_bpm: 120.0,
            keep_notes: true,
            running: None,
            result: None,
            error: None,
            adjust: Adjustment::default(),
        }
    }
}

const SENSITIVITIES: [(TempoSensitivity, &str, &str); 4] = [
    (
        TempoSensitivity::Constant,
        "Un solo BPM",
        "Para música electrónica o grabada con claqueta.",
    ),
    (
        TempoSensitivity::Low,
        "Solo cambios claros",
        "Ignora las pequeñas variaciones de una banda en vivo.",
    ),
    (
        TempoSensitivity::Medium,
        "Normal",
        "Equilibrio entre precisión y número de cambios.",
    ),
    (
        TempoSensitivity::High,
        "Seguir cada variación",
        "Para grabaciones sin claqueta. Puede crear muchos cambios.",
    ),
];

fn sensitivity_name(value: TempoSensitivity) -> &'static str {
    SENSITIVITIES
        .iter()
        .find(|(sensitivity, _, _)| *sensitivity == value)
        .map_or("", |(_, name, _)| name)
}

pub fn render(ui: &mut Ui, state: &mut AppState, detect: &mut TempoDetectState) {
    ui.strong("Detectar BPM y cambios de tempo");
    let loaded: Vec<(String, String)> = state
        .audio
        .stems
        .iter()
        .filter(|stem| stem.path.is_some())
        .map(|stem| (stem.id.clone(), stem.name.clone()))
        .collect();
    let chosen = detect
        .stem
        .clone()
        .filter(|id| loaded.iter().any(|(loaded, _)| loaded == id))
        .or_else(|| {
            // The full mix always carries the beat; drums may rest for minutes.
            ["song", "drums"]
                .iter()
                .find(|id| loaded.iter().any(|(loaded, _)| loaded == *id))
                .map(|id| (*id).to_string())
        })
        .or_else(|| loaded.first().map(|(id, _)| id.clone()));
    let Some(chosen) = chosen else {
        ui.label(RichText::new("Carga un audio para poder analizarlo.").color(COLOR_TEXT_MUTED));
        return;
    };
    let name = |id: &str| {
        loaded
            .iter()
            .find(|(loaded, _)| loaded == id)
            .map_or("", |(_, name)| name.as_str())
    };
    ui.add_enabled_ui(detect.running.is_none(), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Pista:");
            egui::ComboBox::from_id_salt("tempo_detect_stem")
                .selected_text(name(&chosen))
                .show_ui(ui, |ui| {
                    for (id, name) in &loaded {
                        if ui.selectable_label(*id == chosen, name).clicked() {
                            detect.stem = Some(id.clone());
                        }
                    }
                });
            ui.label("Cambios:");
            egui::ComboBox::from_id_salt("tempo_detect_sensitivity")
                .selected_text(sensitivity_name(detect.sensitivity))
                .show_ui(ui, |ui| {
                    for (value, name, hint) in SENSITIVITIES {
                        ui.selectable_value(&mut detect.sensitivity, value, name)
                            .on_hover_text(hint);
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut detect.use_expected, "Sé el BPM aproximado:")
                .on_hover_text("Evita que se detecte el doble o la mitad.");
            ui.add_enabled(
                detect.use_expected,
                egui::DragValue::new(&mut detect.expected_bpm)
                    .range(50.0..=220.0)
                    .speed(0.5),
            );
            if ui.button("Detectar").clicked() {
                start(ui.ctx(), state, detect, &chosen);
            }
        });
    });
    poll(detect);
    if detect.running.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Analizando el audio…");
        });
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
    if let Some(error) = &detect.error {
        ui.colored_label(COLOR_ERROR, error);
    }
    if let Some(result) = detect.result.clone() {
        review(ui, state, detect, &result);
    }
}

fn start(ctx: &egui::Context, state: &AppState, detect: &mut TempoDetectState, stem: &str) {
    let Some(path) = state
        .audio
        .stems
        .iter()
        .find(|loaded| loaded.id == stem)
        .and_then(|loaded| loaded.path.clone())
    else {
        return;
    };
    detect.result = None;
    detect.error = None;
    detect.adjust = Adjustment::default();
    let work = TempoWork {
        path,
        sensitivity: detect.sensitivity,
        expected: detect.use_expected.then_some(detect.expected_bpm),
    };
    match Running::start(ctx, work) {
        Ok(running) => detect.running = Some(Arc::new(running)),
        Err(error) => detect.error = Some(error),
    }
}

fn poll(detect: &mut TempoDetectState) {
    match detect.running.as_ref().and_then(|running| running.poll()) {
        Some(Ok(result)) => detect.result = Some(Arc::new(result)),
        Some(Err(error)) => detect.error = Some(error),
        None => return,
    }
    detect.running = None;
}

fn review(
    ui: &mut Ui,
    state: &mut AppState,
    detect: &mut TempoDetectState,
    result: &TempoDetection,
) {
    let scale = detect.adjust.scale;
    let sections = &result.sections;
    let (low, high) = sections
        .iter()
        .fold((f64::MAX, 0.0f64), |(low, high), section| {
            (low.min(section.bpm * scale), high.max(section.bpm * scale))
        });
    ui.horizontal_wrapped(|ui| {
        let summary = if sections.len() == 1 {
            format!("{low:.2} BPM, sin cambios de tempo")
        } else {
            format!(
                "{} cambios de tempo, entre {low:.2} y {high:.2} BPM",
                sections.len() - 1
            )
        };
        ui.colored_label(COLOR_ACCENT_TEAL, summary);
        let (text, color) = match result.confidence {
            c if c >= 0.7 => ("Pulso claro", COLOR_ACCENT_TEAL),
            c if c >= 0.45 => ("Pulso dudoso: revisa con el metrónomo", COLOR_WARNING),
            _ => (
                "Pulso poco fiable: prueba otra pista o indica el BPM",
                COLOR_ERROR,
            ),
        };
        ui.colored_label(color, format!("· {text}"));
    });
    egui::ScrollArea::vertical()
        .id_salt("tempo_detect_sections")
        .max_height(130.0)
        .show(ui, |ui| {
            for section in sections {
                ui.push_id(section.beat, |ui| {
                    ui.horizontal(|ui| {
                        let seconds = section.seconds.max(0.0);
                        ui.monospace(format!(
                            "{}:{:06.3}",
                            (seconds / 60.0) as u32,
                            seconds % 60.0
                        ));
                        ui.label(format!("{:.3} BPM", section.bpm * scale));
                        if ui.small_button("Ir").clicked() {
                            state.audio.seek(seconds as f32);
                        }
                    });
                });
            }
        });
    ui.horizontal_wrapped(|ui| {
        ui.label("Corregir:");
        if ui
            .add_enabled(scale > 0.5, egui::Button::new("BPM ÷ 2"))
            .clicked()
        {
            detect.adjust.scale *= 0.5;
        }
        if ui
            .add_enabled(scale < 2.0, egui::Button::new("BPM × 2"))
            .clicked()
        {
            detect.adjust.scale *= 2.0;
        }
        ui.separator();
        ui.label("Inicio de compás:");
        if ui.button("◀").on_hover_text("Un pulso antes").clicked() {
            detect.adjust.shift -= 1;
        }
        if ui.button("▶").on_hover_text("Un pulso después").clicked() {
            detect.adjust.shift += 1;
        }
        ui.label(format!("{:+}", detect.adjust.shift));
    });
    ui.checkbox(&mut detect.keep_notes, "Mantener notas y eventos en su segundo actual")
        .on_hover_text("Activado: todo sigue sonando en el mismo momento y solo cambia la cuadrícula. Desactivado: notas y eventos conservan su compás y se mueven con el nuevo tempo.");
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Aplicar al proyecto")
            .on_hover_text("Reemplaza todos los tempos y el offset. Se puede deshacer con Ctrl+Z.")
            .clicked()
        {
            apply(state, result, detect.adjust, detect.keep_notes);
        }
        if ui.button("Descartar").clicked() {
            detect.result = None;
        }
        ui.label(
            RichText::new("Compruébalo con el metrónomo (M).")
                .small()
                .color(COLOR_TEXT_MUTED),
        );
    });
}

/// Chart offset and tempo map. Tick 0 opens the first measure of the audio.
fn tempo_map(
    found: &TempoDetection,
    adjust: Adjustment,
    resolution: u32,
    measure_ticks: i64,
) -> (f32, Vec<BpmChange>) {
    let ticks_per_beat = f64::from(resolution) * adjust.scale;
    let measure = (measure_ticks as f64 / ticks_per_beat).max(0.25);
    let mut origin = found.downbeat as f64 + f64::from(adjust.shift) / adjust.scale;
    while found.beat_seconds(origin - measure) >= 0.0 {
        origin -= measure;
    }
    while found.beat_seconds(origin) < 0.0 {
        origin += measure;
    }
    let mut changes: Vec<BpmChange> = Vec::new();
    for section in &found.sections {
        let tick = ((section.beat as f64 - origin) * ticks_per_beat).round() as i64;
        let bpm = (section.bpm * adjust.scale) as f32;
        if tick <= 0 {
            // Later sections win until the one that is active at tick 0.
            changes.clear();
        }
        changes.push(BpmChange {
            tick: if changes.is_empty() { 0 } else { tick },
            bpm,
        });
    }
    let offset = (found.beat_seconds(origin) * 1_000.0).round() / 1_000.0;
    (offset as f32, changes)
}

fn first_content_seconds(document: &ProjectDocument, timing: &TimingEngine) -> Option<f64> {
    let notes = document
        .tracks
        .iter()
        .flat_map(|track| track.notes.iter().map(|note| note.tick));
    let events = document.events.iter().map(|event| event.tick);
    notes
        .chain(events)
        .min()
        .map(|tick| f64::from(timing.tick_to_seconds(tick)))
}

/// Moves everything placed in ticks so it stays at the same second.
fn keep_seconds(document: &mut ProjectDocument, old: &TimingEngine, new: &TimingEngine) {
    let moved = |tick: i64| new.seconds_to_tick(old.tick_to_seconds(tick));
    let span = |tick: i64, length: i64| {
        if length > 0 {
            (moved(tick + length) - moved(tick)).max(1)
        } else {
            length
        }
    };
    for track in &mut document.tracks {
        for note in &mut track.notes {
            (note.tick, note.length) = (moved(note.tick), span(note.tick, note.length));
        }
        for phrase in &mut track.star_power_phrases {
            (phrase.tick, phrase.length) = (moved(phrase.tick), span(phrase.tick, phrase.length));
        }
    }
    for event in &mut document.events {
        event.tick = moved(event.tick);
    }
    let beat = i64::from(document.resolution.max(1));
    for change in document.time_signatures.iter_mut().filter(|c| c.tick > 0) {
        change.tick = (moved(change.tick) + beat / 2) / beat * beat;
    }
    // If two land on the same beat the later one is in force.
    document.time_signatures.reverse();
    let mut seen = std::collections::HashSet::new();
    document
        .time_signatures
        .retain(|change| seen.insert(change.tick));
    document.time_signatures.reverse();
}

fn apply(state: &mut AppState, found: &TempoDetection, adjust: Adjustment, keep_notes: bool) {
    let old = state.document.clone();
    let signature = active_signature(0, old.resolution, &old.time_signatures);
    let measure_ticks = i64::from(old.resolution) * 4 * i64::from(signature.numerator)
        / (1i64 << signature.denominator_power.min(6));
    let old_timing = TimingEngine::new(old.resolution, old.offset, &old.bpm_changes);
    let (mut offset, mut changes) = tempo_map(found, adjust, old.resolution, measure_ticks);
    if keep_notes {
        if let Some(first) = first_content_seconds(&old, &old_timing) {
            if f64::from(offset) > first {
                // Nothing can sit before tick 0: open earlier measures for it.
                let bpm = f64::from(changes[0].bpm);
                let measure_seconds =
                    measure_ticks as f64 / f64::from(old.resolution) * 60.0 / bpm;
                let extra = ((f64::from(offset) - first) / measure_seconds).ceil();
                offset -= (extra * measure_seconds) as f32;
                for change in changes.iter_mut().skip(1) {
                    change.tick += extra as i64 * measure_ticks;
                }
            }
        }
    }
    let mut new = old.clone();
    new.offset = offset;
    new.bpm_changes = changes;
    if keep_notes {
        let new_timing = TimingEngine::new(new.resolution, new.offset, &new.bpm_changes);
        keep_seconds(&mut new, &old_timing, &new_timing);
    }
    let count = new.bpm_changes.len();
    let first = new.bpm_changes[0].bpm;
    state.history.execute(
        Command::ReplaceDocument {
            old: Box::new(old),
            new: Box::new(new),
        },
        &mut state.document,
    );
    state.refresh_timing();
    state.set_status(
        if count == 1 {
            format!("Tempo aplicado: {first:.2} BPM, offset {offset:.3} s.")
        } else {
            format!("Tempo aplicado: {count} tramos desde {first:.2} BPM, offset {offset:.3} s.")
        },
        COLOR_ACCENT_TEAL,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_audio::tempo::TempoSection;
    use editor_core::document::{ChartEvent, Note, TimeSignatureChange, Track};

    /// 40 beats at 120 from 0.25 s, then 100 BPM.
    fn detection(downbeat: usize) -> TempoDetection {
        TempoDetection {
            sections: vec![
                TempoSection {
                    beat: 0,
                    seconds: 0.25,
                    bpm: 120.0,
                },
                TempoSection {
                    beat: 40,
                    seconds: 20.25,
                    bpm: 100.0,
                },
            ],
            beat_count: 80,
            downbeat,
            confidence: 1.0,
        }
    }

    fn engine((offset, changes): &(f32, Vec<BpmChange>)) -> TimingEngine {
        TimingEngine::new(192, *offset, changes)
    }

    #[test]
    fn the_map_puts_measures_and_tempo_changes_on_the_detected_seconds() {
        let map = tempo_map(&detection(0), Adjustment::default(), 192, 768);
        assert_eq!(map.0, 0.25);
        assert_eq!(map.1[1].tick, 40 * 192);
        assert!((engine(&map).tick_to_seconds(41 * 192) - 20.85).abs() < 0.001);

        // The measure opens on the third beat, so two beats are a pickup.
        let map = tempo_map(&detection(2), Adjustment::default(), 192, 768);
        assert_eq!((map.0, map.1[1].tick), (1.25, 38 * 192));
        assert!((engine(&map).tick_to_seconds(38 * 192) - 20.25).abs() < 0.001);
    }

    #[test]
    fn corrections_change_the_grid_but_not_where_the_tempo_changes_sound() {
        for scale in [0.5, 1.0, 2.0] {
            for shift in -3..=3 {
                let map = tempo_map(&detection(1), Adjustment { scale, shift }, 192, 768);
                assert!(map.0 >= 0.0);
                assert_eq!(map.1[0].bpm, 120.0 * scale as f32);
                let change = engine(&map).tick_to_seconds(map.1[1].tick);
                assert!((change - 20.25).abs() < 0.001, "{scale} {shift} {change}");
            }
        }
    }

    #[test]
    fn applying_keeps_notes_on_their_second_and_undoes_in_one_step() {
        let mut state = AppState::new();
        let mut track = Track::new("ExpertSingle");
        // Includes a note before the first detected measure.
        track.notes = vec![Note::new_tap(0, 0), Note::new_tap(9_600, 2)];
        track.notes[1].length = 192;
        state.document.tracks = vec![track];
        state.document.events = vec![ChartEvent::new(4_800, "section a")];
        state.document.time_signatures.push(TimeSignatureChange {
            tick: 7_680,
            numerator: 3,
            denominator_power: 2,
        });
        state.refresh_timing();
        let before = state.document.clone();
        let seconds = |state: &AppState| -> Vec<f32> {
            let notes = &state.document.tracks[0].notes;
            [
                notes[0].tick,
                notes[1].tick,
                notes[1].tick + notes[1].length,
                state.document.events[0].tick,
            ]
            .map(|tick| state.timing.tick_to_seconds(tick))
            .to_vec()
        };
        let old = seconds(&state);
        apply(&mut state, &detection(2), Adjustment::default(), true);
        assert_eq!(state.document.bpm_changes.len(), 2);
        for (new, old) in seconds(&state).iter().zip(&old) {
            assert!((new - old).abs() < 0.003, "{new} {old}");
        }
        assert_eq!(state.document.time_signatures[1].tick % 192, 0);
        let change = state.document.bpm_changes[1].tick;
        assert!((state.timing.tick_to_seconds(change) - 20.25).abs() < 0.001);
        assert!(state.undo());
        assert_eq!(state.document.tracks, before.tracks);
        assert_eq!(state.document.bpm_changes, before.bpm_changes);
        assert_eq!(state.document.offset, before.offset);

        apply(&mut state, &detection(0), Adjustment::default(), false);
        assert_eq!(state.document.tracks, before.tracks);
        assert_eq!(state.document.offset, 0.25);
    }
}
