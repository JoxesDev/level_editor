//! Native tempo map, tap tempo, audio offset and meter editor.
use crate::compact::FitScreen;
use crate::app_state::AppState;
use crate::tempo_detect::{self, TempoDetectState};
use crate::theme::{COLOR_ACCENT_TEAL, COLOR_TEXT_MUTED, COLOR_WARNING};
use editor_core::commands::Command;
use editor_core::document::TimeSignatureChange;
use editor_timing::meter::{active_signature, format_position};
use egui::{Context, Id, Ui};
use std::collections::VecDeque;
use uuid::Uuid;

#[derive(Clone, Default)]
struct TapTempo {
    times: VecDeque<f64>,
}
impl TapTempo {
    fn tap(&mut self, now: f64) -> Option<f32> {
        if !now.is_finite() {
            return None;
        }
        if let Some(previous) = self.times.back() {
            if now <= *previous || now - previous > 3.0 {
                self.times.clear();
            } else if now - previous < 0.02 {
                return self.bpm();
            }
        }
        self.times.push_back(now);
        while self.times.len() > 6 {
            self.times.pop_front();
        }
        self.bpm()
    }
    fn bpm(&self) -> Option<f32> {
        if self.times.len() < 2 {
            return None;
        }
        let average = (self.times.back()? - self.times.front()?) / (self.times.len() - 1) as f64;
        (average > 0.0).then(|| ((60.0 / average * 10.0).round() / 10.0) as f32)
    }
}

#[derive(Clone)]
struct SyncToolsState {
    was_open: bool,
    document_id: Option<Uuid>,
    follow_cursor: bool,
    target_tick: i64,
    bpm: f32,
    numerator: u32,
    denominator_power: u32,
    offset: f32,
    offset_dirty: bool,
    tap: TapTempo,
    detect: TempoDetectState,
}
impl Default for SyncToolsState {
    fn default() -> Self {
        Self {
            was_open: false,
            document_id: None,
            follow_cursor: true,
            target_tick: 0,
            bpm: 120.0,
            numerator: 4,
            denominator_power: 2,
            offset: 0.0,
            offset_dirty: false,
            tap: TapTempo::default(),
            detect: TempoDetectState::default(),
        }
    }
}

pub fn render_sync_tools(ctx: &Context, state: &mut AppState) {
    let open_id = Id::new("show_sync_tools");
    let storage_id = Id::new("native_sync_tools_state");
    let mut open = ctx
        .data_mut(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let mut tools = ctx
        .data_mut(|data| data.get_temp::<SyncToolsState>(storage_id))
        .unwrap_or_default();
    if !open {
        tools.was_open = false;
        ctx.data_mut(|data| data.insert_temp(storage_id, tools));
        return;
    }
    let cursor_tick = state
        .snap
        .snap(
            state.timing.seconds_to_tick(state.audio.playhead_seconds),
            state.document.resolution,
        )
        .max(0);
    if !tools.was_open || tools.document_id != Some(state.document.id) {
        // Closing the window keeps an analysis; opening another song does not.
        let detect = if tools.document_id == Some(state.document.id) {
            std::mem::take(&mut tools.detect)
        } else {
            TempoDetectState::default()
        };
        tools = SyncToolsState {
            detect,
            was_open: true,
            document_id: Some(state.document.id),
            target_tick: cursor_tick,
            bpm: state.timing.bpm_at_tick(cursor_tick),
            offset: state.document.offset,
            ..Default::default()
        };
        let signature = active_signature(
            cursor_tick,
            state.document.resolution,
            &state.document.time_signatures,
        );
        tools.numerator = signature.numerator;
        tools.denominator_power = signature.denominator_power;
    }
    if tools.follow_cursor {
        tools.target_tick = cursor_tick;
    }
    if !tools.offset_dirty {
        tools.offset = state.document.offset;
    }
    egui::Window::new("Sincronización: tempo, compás y offset")
        .id(Id::new("native_sync_tools_window"))
        .open(&mut open)
        .default_width(650.0)
        .max_width((ctx.screen_rect().width() - 40.0).max(300.0))
        .max_height((ctx.screen_rect().height() - 100.0).max(300.0))
        .vscroll(true)
        .fit(ctx).show(ctx, |ui| {
            ui.label("Los cambios se aplican desde su tick y se pueden deshacer.");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut tools.follow_cursor, "Usar posición del cursor");
                ui.label("Tick:");
                ui.add_enabled(!tools.follow_cursor, egui::DragValue::new(&mut tools.target_tick).range(0..=i64::MAX).speed(1.0));
                ui.monospace(format_position(tools.target_tick, state.document.resolution, &state.document.time_signatures));
            });
            ui.separator();
            tempo_detect::render(ui, state, &mut tools.detect);
            ui.separator();
            ui.strong("Tempo (BPM)");
            ui.horizontal_wrapped(|ui| {
                ui.label("Nuevo BPM:");
                ui.add(egui::DragValue::new(&mut tools.bpm).range(0.1..=10000.0).speed(0.1).max_decimals(3));
                if ui.button("Aplicar tempo en este tick").clicked() { state.set_bpm_at_tick(tools.target_tick, tools.bpm); }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Tap Tempo").on_hover_text("Pulsa al ritmo de la música; promedia los últimos seis golpes.").clicked() {
                    if let Some(bpm) = tools.tap.tap(ctx.input(|input| input.time)) { tools.bpm = bpm; }
                }
                if let Some(bpm) = tools.tap.bpm() { ui.colored_label(COLOR_ACCENT_TEAL, format!("{bpm:.1} BPM · {} golpes", tools.tap.times.len())); }
                else { ui.label(egui::RichText::new("Pulsa al menos dos veces").color(COLOR_TEXT_MUTED)); }
                if ui.small_button("Reiniciar taps").clicked() { tools.tap = TapTempo::default(); }
            });
            ui.label(egui::RichText::new("Una pausa de más de 3 segundos inicia una medición nueva. El resultado queda pendiente de Aplicar.").small().color(COLOR_TEXT_MUTED));
            tempo_list(ui, state, &mut tools);
            ui.separator();
            ui.strong("Compás");
            ui.label(egui::RichText::new("4/4 = cuatro negras por compás. 6/8 = seis corcheas. La cuadrícula de notas se elige por separado.").small().color(COLOR_TEXT_MUTED));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut tools.numerator).range(1..=32).speed(1.0));
                ui.label("/");
                egui::ComboBox::from_id_salt("sync_signature_denominator").selected_text((1u32 << tools.denominator_power.min(4)).to_string()).show_ui(ui, |ui| {
                    for power in 0..=4 { ui.selectable_value(&mut tools.denominator_power, power, (1u32 << power).to_string()); }
                });
                if ui.button("Aplicar compás en este tick").clicked() {
                    set_signature(state, tools.target_tick, tools.numerator, tools.denominator_power);
                }
            });
            signature_list(ui, state, &mut tools);
            ui.separator();
            ui.strong("Offset de audio (segundos)");
            ui.label(egui::RichText::new("Desplaza la cuadrícula respecto del audio para alinear el primer pulso.").small().color(COLOR_TEXT_MUTED));
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::DragValue::new(&mut tools.offset).speed(0.001).range(-3600.0..=3600.0).min_decimals(3).suffix(" s")).changed() { tools.offset_dirty = true; }
                ui.label(format!("Actual: {:.3} s", state.document.offset));
            });
            if ui.add(egui::Slider::new(&mut tools.offset, -2.0..=2.0).step_by(0.005).show_value(false).clamping(egui::SliderClamping::Never)).changed() { tools.offset_dirty = true; }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(tools.offset_dirty && tools.offset.is_finite(), egui::Button::new("Aplicar offset")).clicked() {
                    apply_offset(state, tools.offset); tools.offset_dirty = false;
                }
                if ui.add_enabled(tools.offset_dirty, egui::Button::new("Cancelar offset")).clicked() {
                    tools.offset = state.document.offset; tools.offset_dirty = false;
                }
            });
        });
    tools.was_open = open;
    ctx.data_mut(|data| {
        data.insert_temp(storage_id, tools);
        data.insert_temp(open_id, open);
    });
}

fn tempo_list(ui: &mut Ui, state: &mut AppState, tools: &mut SyncToolsState) {
    ui.label(format!(
        "Cambios de tempo ({})",
        state.document.bpm_changes.len()
    ));
    let mut changes = state.document.bpm_changes.clone();
    changes.sort_by_key(|change| change.tick);
    egui::ScrollArea::vertical()
        .id_salt("sync_tempo_list")
        .max_height(150.0)
        .show(ui, |ui| {
            for change in changes {
                ui.push_id(("bpm", change.tick), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!(
                            "{}t · {:.3}s",
                            change.tick,
                            state.timing.tick_to_seconds(change.tick)
                        ));
                        ui.label(format!("{:.3} BPM", change.bpm));
                        if ui.small_button("Editar tempo").clicked() {
                            tools.follow_cursor = false;
                            tools.target_tick = change.tick;
                            tools.bpm = change.bpm;
                        }
                        if ui.small_button("Ir").clicked() {
                            state.audio.seek(state.timing.tick_to_seconds(change.tick));
                        }
                        if ui
                            .add_enabled(
                                change.tick != 0,
                                egui::Button::new("Eliminar tempo").small(),
                            )
                            .clicked()
                        {
                            delete_tempo(state, change.tick);
                        }
                    })
                });
            }
        });
}
fn signature_list(ui: &mut Ui, state: &mut AppState, tools: &mut SyncToolsState) {
    ui.label(format!(
        "Cambios de compás ({})",
        state.document.time_signatures.len()
    ));
    let mut changes = state.document.time_signatures.clone();
    changes.sort_by_key(|change| change.tick);
    egui::ScrollArea::vertical()
        .id_salt("sync_signature_list")
        .max_height(150.0)
        .show(ui, |ui| {
            for change in changes {
                ui.push_id(("meter", change.tick), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!(
                            "{}t · {:.3}s",
                            change.tick,
                            state.timing.tick_to_seconds(change.tick)
                        ));
                        ui.label(format!(
                            "{}/{}",
                            change.numerator,
                            1u32 << change.denominator_power.min(4)
                        ));
                        if ui.small_button("Editar compás").clicked() {
                            tools.follow_cursor = false;
                            tools.target_tick = change.tick;
                            tools.numerator = change.numerator.clamp(1, 32);
                            tools.denominator_power = change.denominator_power.min(4);
                        }
                        if ui.small_button("Ir").clicked() {
                            state.audio.seek(state.timing.tick_to_seconds(change.tick));
                        }
                        if ui
                            .add_enabled(
                                change.tick != 0,
                                egui::Button::new("Eliminar compás").small(),
                            )
                            .clicked()
                        {
                            delete_signature(state, change.tick);
                        }
                    })
                });
            }
        });
}

fn apply_offset(state: &mut AppState, offset: f32) -> bool {
    if !offset.is_finite() || offset == state.document.offset {
        return false;
    }
    let old = state.document.clone();
    let mut new = old.clone();
    new.offset = offset;
    state.history.execute(
        Command::ReplaceDocument {
            old: Box::new(old),
            new: Box::new(new),
        },
        &mut state.document,
    );
    state.refresh_timing();
    state.set_status(
        format!("Offset actualizado a {offset:.3} s."),
        COLOR_ACCENT_TEAL,
    );
    true
}
fn delete_tempo(state: &mut AppState, tick: i64) -> bool {
    if tick == 0 {
        return false;
    }
    let old_bpms = state.document.bpm_changes.clone();
    let new_bpms: Vec<_> = old_bpms
        .iter()
        .filter(|change| change.tick != tick)
        .cloned()
        .collect();
    if new_bpms.len() == old_bpms.len() {
        return false;
    }
    state.history.execute(
        Command::SetBpmChanges { old_bpms, new_bpms },
        &mut state.document,
    );
    state.refresh_timing();
    state.set_status("Cambio de tempo eliminado.", COLOR_WARNING);
    true
}
fn set_signature(state: &mut AppState, tick: i64, numerator: u32, denominator_power: u32) -> bool {
    if tick < 0 || !(1..=32).contains(&numerator) || denominator_power > 4 {
        return false;
    }
    let old = state.document.time_signatures.clone();
    let mut new = old.clone();
    new.retain(|change| change.tick != tick);
    new.push(TimeSignatureChange {
        tick,
        numerator,
        denominator_power,
    });
    if !new.iter().any(|change| change.tick == 0) {
        new.push(TimeSignatureChange {
            tick: 0,
            numerator: 4,
            denominator_power: 2,
        });
    }
    new.sort_by_key(|change| change.tick);
    if old == new {
        return false;
    }
    state
        .history
        .execute(Command::SetTimeSignatures { old, new }, &mut state.document);
    state.set_status(
        format!(
            "Compás {numerator}/{} desde el tick {tick}.",
            1u32 << denominator_power
        ),
        COLOR_ACCENT_TEAL,
    );
    true
}
fn delete_signature(state: &mut AppState, tick: i64) -> bool {
    if tick == 0 {
        return false;
    }
    let old = state.document.time_signatures.clone();
    let new: Vec<_> = old
        .iter()
        .filter(|change| change.tick != tick)
        .cloned()
        .collect();
    if old.len() == new.len() {
        return false;
    }
    state
        .history
        .execute(Command::SetTimeSignatures { old, new }, &mut state.document);
    state.set_status("Cambio de compás eliminado.", COLOR_WARNING);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_tempo_uses_six_recent_taps_and_resets_after_a_pause() {
        let mut tap = TapTempo::default();
        assert_eq!(tap.tap(0.0), None);
        assert_eq!(tap.tap(0.5), Some(120.0));
        for time in [1.0, 1.5, 2.0, 2.5] {
            tap.tap(time);
        }
        assert_eq!(tap.bpm(), Some(120.0));
        assert_eq!(tap.times.len(), 6);
        tap.tap(2.75);
        assert_eq!(tap.times.front(), Some(&0.5));
        assert_eq!(tap.bpm(), Some(133.3));
        assert_eq!(tap.tap(7.0), None);
        assert_eq!(tap.tap(8.0), Some(60.0));
        assert_eq!(tap.tap(f64::NAN), None);
        assert_eq!(tap.bpm(), Some(60.0));
    }
    #[test]
    fn tempo_meter_and_offset_edits_use_history_and_keep_initial_entries() {
        let mut state = AppState::new();
        assert!(!delete_tempo(&mut state, 0));
        assert!(!delete_signature(&mut state, 0));
        let before = state.timing.tick_to_seconds(192);
        assert!(apply_offset(&mut state, 0.125));
        assert!((state.timing.tick_to_seconds(192) - before - 0.125).abs() < 0.0001);
        assert!(state.undo());
        assert_eq!(state.document.offset, 0.0);
        assert!(!apply_offset(&mut state, f32::NAN));
        assert!(set_signature(&mut state, 768, 6, 3));
        assert_eq!(
            active_signature(768, 192, &state.document.time_signatures).numerator,
            6
        );
        assert!(delete_signature(&mut state, 768));
        assert_eq!(state.document.time_signatures.len(), 1);
        assert!(state.undo());
        assert_eq!(state.document.time_signatures.len(), 2);
        assert!(state.set_bpm_at_tick(768, 150.0));
        assert!(delete_tempo(&mut state, 768));
        assert_eq!(state.timing.bpm_at_tick(768), 120.0);
        assert!(state.undo());
        assert_eq!(state.timing.bpm_at_tick(768), 150.0);
    }
}
