use crate::app_state::AppState;
use crate::theme::*;
use egui::{vec2, Color32, Key, Rect, Ui};

pub fn preview_fps_selector(ui: &mut Ui, state: &mut AppState) {
    let fps = &mut state.live_sync.render_fps;
    egui::ComboBox::from_id_salt("unity_preview_fps")
        .width(76.0)
        .selected_text(format!("{fps} FPS"))
        .show_ui(ui, |ui| {
            for rate in [15, 24, 30, 45, 60] {
                ui.selectable_value(fps, rate, format!("{rate} FPS"));
            }
        })
        .response
        .on_hover_text("Límite de captura de Unity. La tasa real depende de la resolución y la carga del nivel.");
}

/// The preview displays frames produced by the actual Game scene in Unity.
pub fn render_tab_preview(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("Juego · Unity");
        if ui.button("Fondo del nivel...").clicked() {
            state.show_metadata_modal = true;
        }
        if ui.button("Fuente del nivel...").clicked() {
            state.show_metadata_modal = true;
        }
        if state.live_sync.is_running() {
            if ui.button("Detener Unity").clicked() {
                state.live_sync.stop();
            }
        } else if ui.button("Iniciar Unity").clicked() {
            if let Err(error) = state.live_sync.start() {
                state.live_sync.last_error = Some(error);
            }
        }
        ui.separator();
        ui.selectable_value(&mut state.preview_1_to_1, true, "100 % · 1:1");
        ui.selectable_value(&mut state.preview_1_to_1, false, "Ajustar");
        ui.separator();
        egui::ComboBox::from_id_salt("unity_resolution")
            .selected_text(format!(
                "{} × {}",
                state.live_sync.render_size.0, state.live_sync.render_size.1
            ))
            .show_ui(ui, |ui| {
                for size in [(1920, 1080), (1280, 720), (960, 540)] {
                    ui.selectable_value(
                        &mut state.live_sync.render_size,
                        size,
                        format!("{} × {}", size.0, size.1),
                    );
                }
            });
        preview_fps_selector(ui, state);
        ui.checkbox(&mut state.preview_autoplay, "Autoplay");
        ui.label("Velocidad:");
        ui.add(
            egui::Slider::new(&mut state.preview_note_speed, 1.0..=7.0)
                .step_by(0.5)
                .suffix(" u/s"),
        );
    });
    ui.horizontal_wrapped(|ui| {
        let connected = state.live_sync.is_connected_unity;
        ui.colored_label(
            if connected {
                COLOR_SUCCESS
            } else {
                COLOR_TEXT_MUTED
            },
            if connected {
                "Unity conectado"
            } else {
                "Esperando al Player de Unity"
            },
        );
        ui.separator();
        ui.label("A · S · J · K · L");
        ui.label(
            egui::RichText::new("Escena, notas, receptores y efectos del juego.")
                .color(COLOR_TEXT_MUTED),
        );
    });

    if !ui.ctx().wants_keyboard_input() {
        ui.input(|i| {
            let keys = [Key::A, Key::S, Key::J, Key::K, Key::L];
            for (lane, key) in keys.iter().enumerate() {
                state.practice_lane_press[lane] = i.key_down(*key);
            }
        });
    } else {
        state.practice_lane_press = [false; 5];
    }
    if !ui.input(|i| i.focused) {
        state.practice_lane_press = [false; 5];
    }

    if let Some(error) = &state.live_sync.last_error {
        ui.colored_label(COLOR_ERROR, error);
    }
    ui.separator();

    if !state.live_sync.frame_is_current() {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                if state.live_sync.is_running() {
                    ui.spinner();
                    ui.label("Preparando la imagen del juego…");
                } else {
                    ui.label("Inicia Unity para previsualizar este nivel con el motor del juego.");
                }
            });
        });
        return;
    }
    let texture = state.live_sync.texture.as_ref().unwrap();
    let pixels = vec2(
        state.live_sync.status.width as f32,
        state.live_sync.status.height as f32,
    );
    let dpi = ui.ctx().pixels_per_point();
    let available = ui.available_size().max(vec2(1.0, 1.0));
    // egui measures logical points; 1:1 means one output pixel per physical display pixel.
    let scale = if state.preview_1_to_1 {
        1.0
    } else {
        (available.x * dpi / pixels.x).min((available.y - 24.0).max(1.0) * dpi / pixels.y)
    };
    ui.label(
        egui::RichText::new(format!(
            "{} × {} · {:.1} % · Revisión {}",
            pixels.x as u32,
            pixels.y as u32,
            scale * 100.0,
            state.live_sync.status.beat_revision
        ))
        .color(COLOR_TEXT_MUTED),
    );
    let size = pixels * scale / dpi;
    egui::ScrollArea::both()
        .id_salt("unity_native_canvas")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
            // Snap the origin to the physical pixel grid as well as keeping pixel-exact size.
            let min = egui::pos2(
                (rect.min.x * dpi).round() / dpi,
                (rect.min.y * dpi).round() / dpi,
            );
            ui.painter().image(
                texture.id(),
                Rect::from_min_size(min, size),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        });
}
