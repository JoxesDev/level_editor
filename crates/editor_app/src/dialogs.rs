use crate::compact::FitScreen;
use crate::app_state::AppState;
use crate::theme::*;
use editor_core::validation::DiagnosticSeverity;
use editor_formats::exporter::export_song_folder;
use egui::{Color32, Context};
use std::path::PathBuf;

pub fn render_dialogs(ctx: &Context, state: &mut AppState) {
    // 1. Validation Modal Dialog
    if state.show_validation_modal {
        let mut open_val = true;
        let mut close_val = false;
        let mut jump_target_sec: Option<f32> = None;

        egui::Window::new("Diagnósticos de Validación del Nivel")
            .collapsible(false)
            .resizable(true)
            .default_size([550.0, 400.0])
            .open(&mut open_val)
            .fit(ctx).show(ctx, |ui| {
                if state.validation_diagnostics.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "¡Excelente! No se encontraron errores ni advertencias.",
                        )
                        .color(COLOR_SUCCESS)
                        .strong(),
                    );
                } else {
                    let err_count = state
                        .validation_diagnostics
                        .iter()
                        .filter(|d| d.severity == DiagnosticSeverity::Error)
                        .count();
                    let warn_count = state.validation_diagnostics.len() - err_count;

                    ui.label(format!(
                        "Resultados: {err_count} errores críticos, {warn_count} advertencias."
                    ));
                    ui.separator();

                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for diag in &state.validation_diagnostics {
                            let (badge, color) = match diag.severity {
                                DiagnosticSeverity::Error => ("[ERROR]", COLOR_ERROR),
                                DiagnosticSeverity::Warning => ("[AVISO]", COLOR_WARNING),
                            };

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(badge).color(color).strong());
                                ui.label(&diag.message);

                                if let Some(tick) = diag.tick {
                                    if ui.button(format!("Ir (tick {tick})")).clicked() {
                                        let sec = state.timing.tick_to_seconds(tick);
                                        jump_target_sec = Some(sec);
                                    }
                                } else if let Some(sec) = diag.time_seconds {
                                    if ui.button(format!("Ir ({sec:.2}s)")).clicked() {
                                        jump_target_sec = Some(sec);
                                    }
                                }
                            });
                            ui.separator();
                        }
                    });
                }

                ui.add_space(8.0);
                if ui.button("Cerrar").clicked() {
                    close_val = true;
                }
            });

        if !open_val || close_val {
            state.show_validation_modal = false;
        }

        if let Some(target) = jump_target_sec {
            state.audio.seek(target);
        }
    }

    // 2. Export Song Level Modal Dialog
    if state.show_export_modal {
        let mut open_export = true;
        let mut close_export = false;
        let mut do_export = false;

        egui::Window::new("Exportar Nivel Compatible con MusicGame2Ds")
            .collapsible(false)
            .resizable(false)
            .default_size([520.0, 320.0])
            .open(&mut open_export)
            .fit(ctx).show(ctx, |ui| {
                ui.label(
                    "Esta acción exportará el archivo chart.beat y config.json al formato que el juego interpreta directamente.",
                );
                ui.separator();

                ui.label(format!("Título: {}", state.document.title));
                ui.label(format!("Pistas a exportar: {}", state.document.tracks.len()));
                ui.label(format!("Eventos a exportar: {}", state.document.events.len()));
                ui.label(format!("Líneas de letras: {}", state.document.lyrics.main.len()));

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Destino:");
                    ui.text_edit_singleline(&mut state.export_dest_path);

                    if ui.button("Examinar...").clicked() {
                        #[cfg(not(target_arch = "wasm32"))]
                        crate::file_dialog::open_folder(
                            "export_folder",
                            "Seleccionar carpeta de exportación",
                        );
                    }
                    if let Some(folder) = crate::file_dialog::take("export_folder") {
                        state.export_dest_path = folder.to_string_lossy().to_string();
                    }
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(
                            egui::RichText::new("Exportar Ahora")
                                .strong()
                                .color(COLOR_SUCCESS),
                        )
                        .clicked()
                    {
                        do_export = true;
                    }

                    if ui.button("Cancelar").clicked() {
                        close_export = true;
                    }
                });
            });

        if !open_export || close_export {
            state.show_export_modal = false;
        }

        if do_export {
            if !state.export_dest_path.trim().is_empty() {
                crate::tabs::tab_ui::finish_pending_edit(state);
                state.capture_audio_settings();
                let out_path = PathBuf::from(&state.export_dest_path);
                match export_song_folder(&state.document, &out_path, true) {
                    Ok(_) => {
                        state.set_status(
                            format!("Nivel exportado con éxito a: {}", out_path.display()),
                            COLOR_SUCCESS,
                        );
                        state.show_export_modal = false;
                    }
                    Err(e) => {
                        state.set_status(format!("Error en exportación: {e}"), COLOR_ERROR);
                    }
                }
            } else {
                state.set_status("Por favor especifica una ruta de destino.", COLOR_WARNING);
            }
        }
    }

    // 3. Melody Audit Modal Dialog
    if state.show_melody_audit_modal {
        let mut open_melody = true;
        let mut close_melody = false;
        let mut jump_target_sec: Option<f32> = None;
        let mut convert_to_hold: Option<(i64, usize, i64)> = None;

        let compact = crate::compact::is_compact(ctx);
        let title = if compact {
            "Auditoría melódica"
        } else {
            "🎵 Auditoría Melódica y Coherencia Musical"
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(true)
            .default_size([640.0, 480.0])
            .open(&mut open_melody)
            .fit(ctx).show(ctx, |ui| {
                if let Some(report) = state.melody_audit_report.clone() {
                    let score = report.musical_coherence_percent;
                    let score_color = if score >= 80.0 {
                        COLOR_SUCCESS
                    } else if score >= 60.0 {
                        Color32::from_rgb(0xF5, 0xA6, 0x23)
                    } else {
                        COLOR_ERROR
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{score:.0}%"))
                                .size(28.0)
                                .strong()
                                .color(score_color),
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Coherencia Melódica")
                                    .strong()
                                    .color(COLOR_TEXT_PRIMARY),
                            );
                            ui.label(
                                egui::RichText::new(if compact {
                                    format!("{} notas evaluadas", report.total_notes_evaluated)
                                } else {
                                    format!(
                                        "Evaluadas {} notas frente al audio de la canción.",
                                        report.total_notes_evaluated
                                    )
                                })
                                .small()
                                .color(COLOR_TEXT_MUTED),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("🔄 Reanalizar").clicked() {
                                state.run_melody_audit();
                            }
                        });
                    });

                    ui.separator();

                    if report.items.is_empty() {
                        ui.add_space(20.0);
                        ui.label(
                            egui::RichText::new(
                                "¡Excelente armonía! No se detectaron contradicciones melódicas ni notas desalineadas.",
                            )
                            .color(COLOR_SUCCESS)
                            .strong(),
                        );
                    } else {
                        let inv_count = report
                            .items
                            .iter()
                            .filter(|i| i.kind == editor_audio::MelodyIssueKind::InvertedPitch)
                            .count();
                        let hold_count = report
                            .items
                            .iter()
                            .filter(|i| i.kind == editor_audio::MelodyIssueKind::HoldCandidate)
                            .count();
                        let ghost_count = report
                            .items
                            .iter()
                            .filter(|i| i.kind == editor_audio::MelodyIssueKind::GhostNote)
                            .count();

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Filtro:");
                            if ui
                                .selectable_label(
                                    state.melody_audit_filter.is_none(),
                                    format!("Todos ({})", report.items.len()),
                                )
                                .clicked()
                            {
                                state.melody_audit_filter = None;
                            }
                            if ui
                                .selectable_label(
                                    state.melody_audit_filter
                                        == Some(editor_audio::MelodyIssueKind::InvertedPitch),
                                    format!("🎼 Dirección Invertida ({inv_count})"),
                                )
                                .clicked()
                            {
                                state.melody_audit_filter =
                                    Some(editor_audio::MelodyIssueKind::InvertedPitch);
                            }
                            if ui
                                .selectable_label(
                                    state.melody_audit_filter
                                        == Some(editor_audio::MelodyIssueKind::HoldCandidate),
                                    format!("〰️ Sugerencias Hold ({hold_count})"),
                                )
                                .clicked()
                            {
                                state.melody_audit_filter =
                                    Some(editor_audio::MelodyIssueKind::HoldCandidate);
                            }
                            if ui
                                .selectable_label(
                                    state.melody_audit_filter
                                        == Some(editor_audio::MelodyIssueKind::GhostNote),
                                    format!("👻 Notas Fantasma ({ghost_count})"),
                                )
                                .clicked()
                            {
                                state.melody_audit_filter =
                                    Some(editor_audio::MelodyIssueKind::GhostNote);
                            }
                        });

                        ui.add_space(4.0);
                        ui.separator();

                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for item in &report.items {
                                    if let Some(f) = state.melody_audit_filter {
                                        if item.kind != f {
                                            continue;
                                        }
                                    }

                                    let (badge, badge_col) = match item.kind {
                                        editor_audio::MelodyIssueKind::InvertedPitch => {
                                            ("[DIRECCIÓN]", Color32::from_rgb(0xF5, 0xA6, 0x23))
                                        }
                                        editor_audio::MelodyIssueKind::HoldCandidate => {
                                            ("[HOLD SUGERIDO]", Color32::from_rgb(0x01, 0xD9, 0xFA))
                                        }
                                        editor_audio::MelodyIssueKind::GhostNote => {
                                            ("[SILENCIO/FANTASMA]", Color32::from_rgb(0xFF, 0x6B, 0x6B))
                                        }
                                    };

                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(badge)
                                                .color(badge_col)
                                                .strong(),
                                        );
                                        let mins = (item.time_seconds / 60.0).floor() as u32;
                                        let secs = item.time_seconds % 60.0;
                                        ui.monospace(format!("{mins:02}:{secs:05.2}"));
                                        ui.label(format!("Carril {}", item.lane + 1));

                                        if let Some(pitch_name) = &item.detected_note_name {
                                            ui.label(
                                                egui::RichText::new(format!("({pitch_name})"))
                                                    .color(COLOR_ACCENT_TEAL)
                                                    .small(),
                                            );
                                        }

                                        if ui.button("▶ Ir al compás").clicked() {
                                            jump_target_sec = Some(item.time_seconds);
                                        }

                                        if let Some(hold_len) = item.suggested_hold_length_ticks {
                                            if ui.button("✨ Convertir a Hold").clicked() {
                                                convert_to_hold =
                                                    Some((item.tick, item.lane, hold_len));
                                            }
                                        }
                                    });

                                    ui.label(
                                        egui::RichText::new(&item.message)
                                            .color(COLOR_TEXT_PRIMARY)
                                            .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("💡 {}", item.suggestion))
                                            .color(COLOR_TEXT_MUTED)
                                            .small(),
                                    );
                                    ui.separator();
                                }
                            });
                    }
                } else {
                    ui.label("No se ha ejecutado ninguna auditoría aún.");
                    if ui.button("Ejecutar Auditoría Ahora").clicked() {
                        state.run_melody_audit();
                    }
                }

                ui.add_space(8.0);
                if ui.button("Cerrar").clicked() {
                    close_melody = true;
                }
            });

        if !open_melody || close_melody {
            state.show_melody_audit_modal = false;
        }

        if let Some(target) = jump_target_sec {
            state.audio.seek(target);
        }

        if let Some((tick, lane, hold_len)) = convert_to_hold {
            if apply_melody_hold_conversion(state, tick, lane, hold_len) {
                state.set_status(
                    format!("Nota convertida a Hold ({hold_len} ticks)."),
                    COLOR_SUCCESS,
                );
                state.run_melody_audit();
            }
        }
    }

    crate::studio::render_metadata(ctx, state);
}

pub(crate) fn apply_melody_hold_conversion(
    state: &mut AppState,
    tick: i64,
    lane: usize,
    hold_len: i64,
) -> bool {
    let track_index = state.document.active_track_index;
    let Some(note) = state
        .document
        .tracks
        .get(track_index)
        .and_then(|track| {
            track
                .notes
                .iter()
                .find(|n| n.tick == tick && editor_core::note_tools::playable_lane(n.lane) as usize == lane)
                .cloned()
        })
    else {
        return false;
    };
    state.history.execute(
        editor_core::commands::Command::ResizeHold {
            track_index,
            note_id: note.id,
            old_length: note.length,
            new_length: hold_len,
        },
        &mut state.document,
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::{Note, Track};

    #[test]
    fn melody_hold_conversion_targets_active_track_and_matching_lane() {
        let mut state = AppState::new();
        state.document.active_track_index = 0;
        state.document.tracks[0].notes = vec![
            Note::new_tap(192, 0),
            Note::new_tap(192, 3),
        ];
        state.document.tracks.push(Track::new("Track2"));
        state.document.tracks.push(Track::new("Track3"));
        state.document.tracks.push(Track::new("Track4"));
        state.document.tracks[3].notes.push(Note::new_tap(192, 3));

        assert!(apply_melody_hold_conversion(&mut state, 192, 3, 96));
        assert_eq!(state.document.tracks[0].notes[0].length, 0);
        assert_eq!(state.document.tracks[0].notes[1].length, 96);
        assert_eq!(state.document.tracks[3].notes[0].length, 0);
    }
}
