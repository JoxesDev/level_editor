use crate::app_state::{AppState, EditorTab};
use crate::theme::*;
use editor_timing::format::{format_measure_beat_tick, format_time_minutes_seconds_ms};
use editor_timing::snap::SnapDivision;
use egui::{Color32, Ui};

pub fn render_header(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal_wrapped(|ui| {
        // App Logo / Title
        ui.label(
            egui::RichText::new("BEAT LEVEL EDITOR")
                .strong()
                .color(COLOR_ACCENT_TEAL),
        );

        ui.separator();

        crate::studio::render_menu(ui, state);

        // File Menu
        if ui.button("Abrir Canción...").clicked() {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Seleccionar carpeta de la canción")
                .pick_folder()
            {
                crate::studio::open_path(state, &folder);
            }
        }

        if ui.button("Guardar Proyecto").clicked() {
            crate::studio::save_project(state, false);
        }

        if ui.button("Abrir .beatproj").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Abrir proyecto del editor")
                .add_filter("Proyecto Beat (*.beatproj)", &["beatproj"])
                .pick_file()
            {
                crate::studio::open_path(state, &path);
            }
        }

        ui.separator();

        // Export & Validate buttons
        if ui
            .button(
                egui::RichText::new("Exportar al Juego")
                    .strong()
                    .color(Color32::from_rgb(0x50, 0xC8, 0x78)),
            )
            .clicked()
        {
            state.show_export_modal = true;
        }

        if ui.button("Validar Nivel").clicked() {
            state.run_validation();
        }

        if ui
            .button(
                egui::RichText::new("🎵 Auditar Melodía")
                    .color(Color32::from_rgb(0x01, 0xD9, 0xFA)),
            )
            .on_hover_text("Audita la coherencia musical entre el audio de la canción y las notas colocadas (pitch, dirección y notas sostenidas)")
            .clicked()
        {
            state.run_melody_audit();
        }

        ui.separator();

        // Undo / Redo
        let can_undo = state.history.can_undo();
        if ui
            .add_enabled(can_undo, egui::Button::new("Deshacer"))
            .clicked()
        {
            state.undo();
            state.set_status("Acción deshecha.", COLOR_TEXT_MUTED);
        }

        let can_redo = state.history.can_redo();
        if ui
            .add_enabled(can_redo, egui::Button::new("Rehacer"))
            .clicked()
        {
            state.redo();
            state.set_status("Acción rehecha.", COLOR_TEXT_MUTED);
        }

        ui.separator();

        // Song Metadata button
        if ui.button("Metadatos Canción").clicked() {
            state.show_metadata_modal = true;
        }
    });

    ui.add_space(4.0);

    // Row 2: 4 Main Tabs & Transport Controls
    ui.horizontal_wrapped(|ui| {
        // Tab buttons
        let tabs = [
            EditorTab::Notas,
            EditorTab::UiEditor,
            EditorTab::Efectos,
            EditorTab::Lyrics,
            EditorTab::Previsualizacion,
        ];

        for tab in tabs {
            let is_active = state.active_tab == tab;
            let text = if is_active {
                egui::RichText::new(tab.name())
                    .strong()
                    .color(COLOR_ACCENT_TEAL)
            } else {
                egui::RichText::new(tab.name()).color(COLOR_TEXT_PRIMARY)
            };

            if ui.selectable_label(is_active, text).clicked() {
                state.active_tab = tab;
            }
        }

        ui.separator();

        // Transport: Start, Play/Pause, Stop
        if ui.button("|<").clicked() {
            state.audio.seek(0.0);
        }

        let play_icon = if state.audio.is_playing {
            "Pausar"
        } else {
            "Reproducir"
        };
        if ui.button(egui::RichText::new(play_icon).strong()).clicked() {
            state.audio.toggle_play_pause();
        }

        if ui.button("Stop").clicked() {
            state.audio.stop();
        }

        ui.separator();

        // Time and Beat Display
        let cur_sec = state.audio.playhead_seconds;
        let cur_tick = state.timing.seconds_to_tick(cur_sec);
        let time_str = format_time_minutes_seconds_ms(cur_sec);
        let beat_str = editor_timing::meter::format_position(cur_tick,state.document.resolution,&state.document.time_signatures);

        ui.label(
            egui::RichText::new(time_str)
                .monospace()
                .color(COLOR_ACCENT_TEAL)
                .strong(),
        );

        ui.label(
            egui::RichText::new(format!("Compás: {beat_str}"))
                .monospace()
                .color(COLOR_TEXT_PRIMARY),
        )
        .on_hover_text("Posición musical: compás, pulso y tick. Configura los compases en Sincronización.");

        render_tempo_control(ui, state, cur_tick);
        crate::studio::render_transport(ui,state);

        ui.separator();

        // Note value controls both the grid lines and placement snapping.
        // Reserve the whole group before wrapping: changing from a short to a
        // longer note value must not push its combo beyond a narrow viewport.
        ui.allocate_ui_with_layout(
            egui::vec2(250.0, ui.spacing().interact_size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label("Cuadrícula:").on_hover_text(
                    "Subdivisión para colocar notas: 1/4 = un pulso, 1/8 = medio pulso, 1/16 = un cuarto de pulso. No cambia el BPM.",
                );
                egui::ComboBox::from_id_salt("snap_combo")
                    .width(170.0)
                    .selected_text(state.snap.label())
                    .show_ui(ui, |ui| {
                        for snap in SnapDivision::all() {
                            ui.selectable_value(&mut state.snap, *snap, snap.label())
                                .on_hover_text(snap.description());
                        }
                    })
                    .response
                    .on_hover_text(state.snap.description());
            },
        );

        ui.separator();

        // Zoom slider
        ui.allocate_ui_with_layout(
            egui::vec2(215.0,ui.spacing().interact_size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label("Zoom:");
                ui.add(egui::Slider::new(&mut state.pixels_per_second, 2.0..=500.0).logarithmic(true));
            },
        );

        // Volume slider
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(205.0,ui.spacing().interact_size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label("Vol:");
                let mut vol = state.audio.volume;
                if ui.add(egui::Slider::new(&mut vol, 0.0..=1.0)).changed() {
                    state.audio.set_volume(vol);
                }
            },
        );
    });

    ui.add_space(2.0);
    ui.separator();
}

#[derive(Clone)]
struct TempoDraft {
    cursor_tick: i64,
    from_cursor: bool,
    bpm: f32,
}

fn render_tempo_control(ui: &mut Ui, state: &mut AppState, cur_tick: i64) {
    let popup_id = ui.make_persistent_id("tempo_popup");
    let draft_id = popup_id.with("draft");
    let active_bpm = state.timing.bpm_at_tick(cur_tick);
    let response = ui
        .button(format!("BPM: {active_bpm:.1}"))
        .on_hover_text("Editar el tempo: pulsos por minuto. Puedes ajustar el BPM inicial o añadir un cambio en el cursor.");
    if response.clicked() {
        // Capture the placement once, so playback cannot move the intended
        // tempo change while the user is entering its value.
        let draft = TempoDraft {
            cursor_tick: state.snap.snap(cur_tick, state.document.resolution),
            from_cursor: false,
            bpm: state.timing.bpm_at_tick(0),
        };
        ui.ctx().data_mut(|data| data.insert_temp(draft_id, draft));
        ui.memory_mut(|memory| memory.toggle_popup(popup_id));
    }

    egui::popup::popup_below_widget(
        ui,
        popup_id,
        &response,
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(300.0);
            let Some(mut draft) = ui.ctx().data(|data| data.get_temp::<TempoDraft>(draft_id))
            else {
                return;
            };
            ui.strong("Tempo (BPM)");
            let old_scope = draft.from_cursor;
            ui.radio_value(&mut draft.from_cursor, false, "Desde el inicio");
            ui.radio_value(&mut draft.from_cursor, true, "Desde el cursor");
            let target_tick = if draft.from_cursor {
                draft.cursor_tick
            } else {
                0
            };
            if old_scope != draft.from_cursor {
                draft.bpm = state.timing.bpm_at_tick(target_tick);
            }
            if draft.from_cursor {
                ui.label(format!(
                    "Posición: {} · tick {target_tick}",
                    format_measure_beat_tick(target_tick, state.document.resolution),
                ));
            }
            ui.horizontal(|ui| {
                ui.label("BPM:");
                ui.add(
                    egui::DragValue::new(&mut draft.bpm)
                        .range(0.1..=1000.0)
                        .speed(0.1)
                        .max_decimals(3)
                        .update_while_editing(false),
                )
                .on_hover_text(
                    "Arrastra para ajustar o haz clic en el número para escribir el BPM.",
                );
            });
            ui.label("Pulsos por minuto. Se conserva cualquier cambio de tempo posterior.");
            ui.horizontal(|ui| {
                if ui.button("Aplicar BPM").clicked() {
                    state.set_bpm_at_tick(target_tick, draft.bpm);
                    ui.memory_mut(|memory| memory.close_popup());
                }
                if ui.button("Cancelar").clicked() {
                    ui.memory_mut(|memory| memory.close_popup());
                }
            });
            ui.ctx().data_mut(|data| data.insert_temp(draft_id, draft));
        },
    );
}
