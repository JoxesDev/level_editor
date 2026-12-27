use crate::app_state::{AppState, EditorTab};
use crate::compact::{is_compact, is_low, toolbar};
use crate::theme::*;
use editor_timing::format::{format_measure_beat_tick, format_time_minutes_seconds_ms};
use editor_timing::snap::SnapDivision;
use egui::Ui;

pub fn render_header(ui: &mut Ui, state: &mut AppState) {
    if is_compact(ui.ctx()) {
        render_compact_header(ui, state);
        return;
    }
    // Row 1: application menus on the left, document actions on the right.
    egui::menu::bar(ui, |ui| {
        ui.label(
            egui::RichText::new("BEAT EDITOR")
                .strong()
                .color(COLOR_ACCENT_TEAL),
        );
        ui.add_space(6.0);
        render_menus(ui, state);

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            render_export(ui, state);
            if !crate::studio::WEB {
                render_unity_toggle(ui, state);
            }
            ui.separator();
            render_redo(ui, state);
            render_undo(ui, state);
            render_save(ui, state);
        });
    });

    ui.add_space(6.0);

    // Row 2: tabs, transport and placement controls.
    ui.horizontal_wrapped(|ui| {
        render_tab_buttons(ui, state);
        ui.separator();
        render_playback(ui, state);
        render_transport_bar(ui, state);
    });

    ui.add_space(4.0);
}

/// Rows that slide sideways, with the controls used most at the start.
fn render_compact_header(ui: &mut Ui, state: &mut AppState) {
    let low = is_low(ui.ctx());
    toolbar(ui, "header_menus", |ui| {
        render_menus(ui, state);
        ui.separator();
        render_save(ui, state);
        render_undo(ui, state);
        render_redo(ui, state);
        if low {
            ui.separator();
            render_tab_buttons(ui, state);
            ui.separator();
        }
        render_export(ui, state);
    });
    if !low {
        toolbar(ui, "header_tabs", |ui| render_tab_buttons(ui, state));
    }
    // Playback stays in place while the rest of its row slides.
    ui.horizontal(|ui| {
        render_playback(ui, state);
        toolbar(ui, "header_transport", |ui| render_transport_bar(ui, state));
    });
}

fn render_menus(ui: &mut Ui, state: &mut AppState) {
    crate::studio::render_file_menu(ui, state);
    crate::studio::render_song_menu(ui, state);
    crate::studio::render_analysis_menu(ui, state);
    crate::studio::render_view_menu(ui, state);
}

fn render_export(ui: &mut Ui, state: &mut AppState) {
    let export = egui::Button::new(
        egui::RichText::new("Exportar al Juego")
            .strong()
            .color(COLOR_BG),
    )
    .fill(COLOR_ACCENT_TEAL);
    if ui
        .add(export)
        .on_hover_text("Exporta la carpeta de la canción lista para el juego.")
        .clicked()
    {
        crate::studio::export_game(state);
    }
}

fn render_redo(ui: &mut Ui, state: &mut AppState) {
    let can_redo = state.history.can_redo();
    if ui
        .add_enabled(can_redo, egui::Button::new("Rehacer").frame(false))
        .on_hover_text("Rehacer (Ctrl+Y)")
        .clicked()
    {
        state.redo();
        state.set_status("Acción rehecha.", COLOR_TEXT_MUTED);
    }
}

fn render_undo(ui: &mut Ui, state: &mut AppState) {
    let can_undo = state.history.can_undo();
    if ui
        .add_enabled(can_undo, egui::Button::new("Deshacer").frame(false))
        .on_hover_text("Deshacer (Ctrl+Z)")
        .clicked()
    {
        state.undo();
        state.set_status("Acción deshecha.", COLOR_TEXT_MUTED);
    }
}

fn render_save(ui: &mut Ui, state: &mut AppState) {
    if ui
        .add(egui::Button::new("Guardar").frame(false))
        .on_hover_text("Guardar proyecto (Ctrl+S)")
        .clicked()
    {
        crate::studio::save_project(state, false);
    }
}

fn render_tab_buttons(ui: &mut Ui, state: &mut AppState) {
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
            egui::RichText::new(tab.name()).color(COLOR_TEXT_MUTED)
        };
        if ui.selectable_label(is_active, text).clicked() {
            state.active_tab = tab;
        }
    }
}

fn render_playback(ui: &mut Ui, state: &mut AppState) {
    if ui
        .add(egui::Button::new("⏮").frame(false))
        .on_hover_text("Ir al inicio")
        .clicked()
    {
        state.audio.seek(0.0);
    }
    let (play_icon, play_hint) = if state.audio.is_playing {
        ("⏸", "Pausar (Espacio)")
    } else {
        ("⏵", "Reproducir (Espacio)")
    };
    if ui
        .add(egui::Button::new(egui::RichText::new(play_icon).color(COLOR_ACCENT_TEAL)).frame(false))
        .on_hover_text(play_hint)
        .clicked()
    {
        state.audio.toggle_play_pause();
    }
    if ui
        .add(egui::Button::new("⏹").frame(false))
        .on_hover_text("Detener")
        .clicked()
    {
        state.audio.stop();
    }
}

fn render_transport_bar(ui: &mut Ui, state: &mut AppState) {
    let cur_sec = state.audio.playhead_seconds;
    let cur_tick = state.timing.seconds_to_tick(cur_sec);
    ui.label(
        egui::RichText::new(format_time_minutes_seconds_ms(cur_sec))
            .monospace()
            .color(COLOR_ACCENT_TEAL)
            .strong(),
    );
    let beat_str = editor_timing::meter::format_position(
        cur_tick,
        state.document.resolution,
        &state.document.time_signatures,
    );
    ui.label(
        egui::RichText::new(beat_str)
            .monospace()
            .color(COLOR_TEXT_MUTED),
    )
    .on_hover_text("Posición musical: compás, pulso y tick. Configura los compases en Canción › Sincronización.");

    render_tempo_control(ui, state, cur_tick);
    crate::studio::render_transport(ui, state);

    ui.separator();

    // Note value controls both the grid lines and placement snapping.
    // Reserve the whole group before wrapping: changing from a short to a
    // longer note value must not push its combo beyond a narrow viewport.
    ui.allocate_ui_with_layout(
        egui::vec2(170.0, ui.spacing().interact_size.y),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(egui::RichText::new("Cuadrícula").color(COLOR_TEXT_MUTED));
            egui::ComboBox::from_id_salt("snap_combo")
                .width(90.0)
                .selected_text(state.snap.label())
                .show_ui(ui, |ui| {
                    for snap in SnapDivision::all() {
                        ui.selectable_value(&mut state.snap, *snap, snap.label())
                            .on_hover_text(snap.description());
                    }
                })
                .response
                .on_hover_text(format!(
                    "Subdivisión para colocar notas (1/4 = un pulso). No cambia el BPM.\n{}",
                    state.snap.description()
                ));
        },
    );

    ui.allocate_ui_with_layout(
        egui::vec2(170.0, ui.spacing().interact_size.y),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(egui::RichText::new("Zoom").color(COLOR_TEXT_MUTED));
            ui.add(
                egui::Slider::new(&mut state.pixels_per_second, 2.0..=500.0)
                    .logarithmic(true)
                    .show_value(false),
            )
            .on_hover_text(format!("{:.0} px/s · Ctrl+rueda", state.pixels_per_second));
        },
    );
}

/// One global switch for the native Unity preview, shared by every tab.
fn render_unity_toggle(ui: &mut Ui, state: &mut AppState) {
    let running = state.live_sync.is_running();
    let connected = running && state.live_sync.is_connected_unity;
    let (dot, hint) = if connected {
        (COLOR_SUCCESS, "Unity conectado. Clic para detener la vista real.")
    } else if running {
        (COLOR_WARNING, "Iniciando Unity… Clic para detener.")
    } else if state.live_sync.last_error.is_some() {
        (COLOR_ERROR, "Unity no pudo iniciar. Clic para reintentar.")
    } else {
        (COLOR_TEXT_MUTED, "Iniciar la vista real del juego en Unity.")
    };
    let mut text = egui::text::LayoutJob::default();
    text.append("⏺ ", 0.0, egui::TextFormat { color: dot, ..Default::default() });
    text.append("Unity", 0.0, egui::TextFormat { color: COLOR_TEXT_PRIMARY, ..Default::default() });
    let mut hover = hint.to_owned();
    if let Some(error) = &state.live_sync.last_error {
        hover.push_str("\n");
        hover.push_str(error);
    }
    if ui.button(text).on_hover_text(hover).clicked() {
        if running {
            state.live_sync.stop();
        } else if let Err(error) = state.live_sync.start() {
            state.live_sync.last_error = Some(error);
        } else {
            state.live_sync.last_error = None;
        }
    }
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
