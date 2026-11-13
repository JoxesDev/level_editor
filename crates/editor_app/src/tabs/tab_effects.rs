use crate::app_state::{AppState, EffectTrackKind};
use crate::theme::*;
use editor_core::commands::Command;
use editor_core::document::ChartEvent;
use editor_core::effects::*;
use egui::{vec2, Align2, Color32, Pos2, Rect, Stroke, Ui};

#[path = "effects_tools.rs"]
mod effects_tools;
#[path = "effects_workspace.rs"]
mod effects_workspace;

pub fn event_category_to_kind(name: &str) -> EffectTrackKind {
    if let Some(clip) = editor_core::keyframes::KeyframeClip::parse(name) {
        return match clip.target {
            editor_core::keyframes::Property::BackgroundColor
            | editor_core::keyframes::Property::ElementsColor => EffectTrackKind::Color,
            editor_core::keyframes::Property::Vignette
            | editor_core::keyframes::Property::Noise
            | editor_core::keyframes::Property::AudioSpectrum => EffectTrackKind::Ambiente,
            editor_core::keyframes::Property::ElementsOpacity
            | editor_core::keyframes::Property::ElementsDistortion => EffectTrackKind::Elementos,
            _ => EffectTrackKind::Fondo,
        };
    }
    let cat = parse_event_string(name);
    match &cat {
        EffectCategory::Background(bg) => match bg {
            BgEffect::Color { .. } => EffectTrackKind::Color,
            BgEffect::Vignette(_)
            | BgEffect::VignetteStart(_)
            | BgEffect::VignetteStop
            | BgEffect::Noise(_)
            | BgEffect::NoiseStart(_)
            | BgEffect::NoiseStop => EffectTrackKind::Ambiente,
            _ => EffectTrackKind::Fondo,
        },
        EffectCategory::Element(el) => match el {
            ElEffect::Color { .. } => EffectTrackKind::Color,
            _ => EffectTrackKind::Elementos,
        },
        EffectCategory::Section(_) => EffectTrackKind::Secciones,
        EffectCategory::Legacy(leg) => match leg {
            LegacyEffect::ThemeColor { .. } | LegacyEffect::ElementsColor { .. } => {
                EffectTrackKind::Color
            }
            _ => EffectTrackKind::Elementos,
        },
        EffectCategory::Unknown(_) => EffectTrackKind::Custom,
    }
}

pub fn render_tab_effects(ui: &mut Ui, state: &mut AppState) {
    let size = ui.available_size().max(vec2(0.0, 0.0));
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());

    // 1. Vertical Split: Top Pane (Catalog, Highway Monitor, Inspector) vs Bottom Pane (Full-Width Timeline)
    let split_id = egui::Id::new("effects_vertical_split_ratio");
    let mut split_ratio: f32 = ui.ctx().data(|d| d.get_temp(split_id)).unwrap_or(0.55);
    let min_top = 230.0_f32.min((rect.height() - 130.0).max(180.0));
    let max_top = (rect.height() - 120.0_f32).max(min_top);
    let top_height = (rect.height() * split_ratio).clamp(min_top, max_top);

    let top_rect = Rect::from_min_size(rect.min, vec2(rect.width(), top_height - 2.0));
    let timeline_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + top_height + 3.0),
        rect.max,
    );

    // Draggable separator across the entire application width
    let sep_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + top_height - 2.0),
        Pos2::new(rect.right(), rect.top() + top_height + 2.0),
    );
    let sep_resp = ui.allocate_rect(sep_rect, egui::Sense::drag());
    if sep_resp.hovered() || sep_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if sep_resp.dragged() {
        let delta_y = ui.input(|i| i.pointer.delta().y);
        let new_top = (top_height + delta_y).clamp(min_top, max_top);
        split_ratio = new_top / rect.height().max(1.0);
        ui.ctx().data_mut(|d| d.insert_temp(split_id, split_ratio));
    }
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.top() + top_height),
            Pos2::new(rect.right(), rect.top() + top_height),
        ],
        Stroke::new(1.0_f32, COLOR_BORDER),
    );

    // 2. Top Area: 3 Columns (Catalog, Highway Monitor, Inspector)
    let gap = ui.spacing().item_spacing.x.min(top_rect.width() / 4.0);
    let content_width = (top_rect.width() - gap * 2.0).max(0.0);
    let catalog_width = 205.0_f32.min(content_width * 0.24);
    let inspector_width = 330.0_f32.min(content_width * 0.38);

    let catalog_rect = Rect::from_min_size(top_rect.min, vec2(catalog_width, top_rect.height()));
    let inspector_rect = Rect::from_min_max(
        Pos2::new(top_rect.right() - inspector_width, top_rect.top()),
        top_rect.max,
    );
    let monitor_rect = Rect::from_min_max(
        Pos2::new(catalog_rect.right() + gap, top_rect.top()),
        Pos2::new(inspector_rect.left() - gap, top_rect.bottom()),
    );

    // Vertical column borders in top pane
    for x in [
        catalog_rect.right() + gap * 0.5,
        inspector_rect.left() - gap * 0.5,
    ] {
        ui.painter().line_segment(
            [
                Pos2::new(x, top_rect.top()),
                Pos2::new(x, top_rect.bottom()),
            ],
            Stroke::new(1.0_f32, COLOR_BORDER),
        );
    }

    // Top-Left: Catalog Pane
    let mut catalog_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("effects_catalog_pane")
            .max_rect(catalog_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    catalog_ui.set_clip_rect(ui.clip_rect().intersect(catalog_rect));
    effects_workspace::catalog(&mut catalog_ui, state);

    // Top-Center: Monitor (Highway Notes & Effects Read-Only)
    let mut monitor_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("effects_monitor_pane")
            .max_rect(monitor_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    monitor_ui.set_clip_rect(ui.clip_rect().intersect(monitor_rect));
    render_effects_notes_monitor(&mut monitor_ui, state);

    // Top-Right: Inspector Pane
    let mut inspector_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("effects_inspector_pane")
            .max_rect(inspector_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    inspector_ui.set_clip_rect(ui.clip_rect().intersect(inspector_rect));
    effects_workspace::inspector(&mut inspector_ui, state);

    // 3. Bottom Pane: CapCut-style Multi-Track Effects Timeline (Full Width Across Application)
    let mut timeline_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("effects_capcut_timeline_pane")
            .max_rect(timeline_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    timeline_ui.set_clip_rect(ui.clip_rect().intersect(timeline_rect));
    effects_workspace::timeline(&mut timeline_ui, state);

    effects_tools::show_window(ui.ctx(), state);
}

// -----------------------------------------------------------------------------
// Catalog
// -----------------------------------------------------------------------------
fn add_event(state: &mut AppState, tick: i64, name: &str) {
    let ev = ChartEvent::new(tick, name);
    let id = ev.id;
    let kind = event_category_to_kind(name);
    let track_id = state.ensure_effect_track_for(kind);
    state.event_track_assignments.insert(id, track_id);
    let cmd = Command::AddEvents { events: vec![ev] };
    state.history.execute(cmd, &mut state.document);
    state.selected_events.clear();
    state.selected_events.insert(id);
    state.set_status(format!("Efecto añadido en tick {tick}"), COLOR_ACCENT_TEAL);
}

fn render_effects_notes_monitor(ui: &mut Ui, state: &mut AppState) {
    let avail = ui.available_size();
    if avail.x <= 10.0 || avail.y <= 10.0 {
        return;
    }

    // Top Header bar of the monitor
    let header_height = 24.0;
    ui.horizontal(|ui| {
        let compact = avail.x < 600.0;
        ui.label(
            egui::RichText::new(if compact { "Monitor" } else { "🎬 Monitor de Efectos y Notas" })
                .strong()
                .color(COLOR_TEXT_PRIMARY),
        );
        if !compact {
            ui.label(
                egui::RichText::new("(Solo visualización · 1:1)")
                    .small()
                    .color(COLOR_TEXT_MUTED),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mins = (state.audio.playhead_seconds / 60.0).floor() as u32;
            let secs = state.audio.playhead_seconds % 60.0;
            ui.monospace(
                egui::RichText::new(format!("{mins:02}:{secs:05.2}"))
                    .color(COLOR_ACCENT_TEAL)
                    .strong(),
            );

            let status_text = if state.audio.is_playing {
                "▶ REPRODUCIENDO"
            } else {
                "⏸ PAUSA"
            };
            let status_color = if state.audio.is_playing {
                COLOR_SUCCESS
            } else {
                COLOR_TEXT_MUTED
            };
            ui.label(egui::RichText::new(status_text).small().color(status_color));

            if state.live_sync.is_running() {
                if ui.small_button("Detener Unity").clicked() {
                    state.live_sync.stop();
                }
            } else if ui.small_button("Iniciar Unity").clicked() {
                if let Err(err) = state.live_sync.start() {
                    state.live_sync.last_error = Some(err);
                }
            }
            super::tab_preview::preview_fps_selector(ui, state);
        });
    });

    ui.add_space(2.0);

    // Monitor Highway Canvas (16:9 centered viewport for strict 1:1 scale parity with Game.unity)
    let canvas_size = vec2(avail.x, (avail.y - header_height - 6.0).max(1.0));
    let (response, painter) = ui.allocate_painter(canvas_size, egui::Sense::click_and_drag());
    let rect = response.rect;

    painter.rect_filled(rect, 4.0, Color32::from_rgb(8, 10, 14));

    let aspect = 16.0 / 9.0;
    let (vw, vh) = if rect.width() / rect.height().max(1.0) > aspect {
        let h = rect.height();
        (h * aspect, h)
    } else {
        let w = rect.width();
        (w, w / aspect)
    };
    let viewport_rect = Rect::from_center_size(rect.center(), vec2(vw.max(1.0), vh.max(1.0)));
    let viewport_painter = painter.with_clip_rect(viewport_rect);

    let base_ppu =
        (viewport_rect.height() / crate::render_helpers::UNITY_CAMERA_HEIGHT_WORLD).max(1.0);
    let note_pps = (state.preview_note_speed.clamp(1.0, 7.0) * base_ppu).max(1.0);
    let default_receptor_y = viewport_rect.top()
        + viewport_rect.height() * crate::render_helpers::UNITY_RECEPTOR_SCREEN_Y;

    let receptor_y = if state.live_sync.frame_is_current() {
        if let Some(texture) = &state.live_sync.texture {
            viewport_painter.image(
                texture.id(),
                viewport_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            default_receptor_y
        } else {
            let res = crate::tabs::tab_notes::draw_notes_highway(
                ui.ctx(),
                &viewport_painter,
                viewport_rect,
                state,
                false,
                response.hover_pos(),
                true,
            );
            res.receptor_y
        }
    } else {
        let res = crate::tabs::tab_notes::draw_notes_highway(
            ui.ctx(),
            &viewport_painter,
            viewport_rect,
            state,
            false,
            response.hover_pos(),
            true, // read_only (1:1 game scale)
        );
        res.receptor_y
    };

    // Frame borders
    painter.rect_stroke(viewport_rect, 2.0, Stroke::new(1.0_f32, COLOR_BORDER));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, COLOR_BORDER));

    // Dragging or clicking on the monitor scrubs or seeks the playhead smoothly at 1:1 note speed
    let cur_time = state.audio.playhead_seconds;
    if response.dragged() {
        let delta_y = ui.input(|i| i.pointer.delta().y);
        let delta_sec = -delta_y / note_pps;
        state.audio.seek(cur_time + delta_sec);
    } else if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let target_sec = cur_time + (receptor_y - pos.y) / note_pps;
            state.audio.seek(target_sec);
        }
    }

    // Overlay active effects HUD tags
    let game_state = editor_preview::evaluator::evaluate_game_state(
        &state.document,
        &state.timing,
        cur_time,
        state.preview_note_speed,
    );
    let mut tags = Vec::new();
    if game_state.flash_alpha > 0.05 {
        tags.push(("⚡ FLASH", Color32::from_rgb(255, 230, 100)));
    }
    if game_state.shake_offset.0 != 0.0 || game_state.shake_offset.1 != 0.0 {
        tags.push(("📳 SHAKE", Color32::from_rgb(255, 120, 120)));
    }
    if (game_state.camera_zoom - 1.0).abs() > 0.01 {
        tags.push(("🔍 ZOOM/BOP", Color32::from_rgb(120, 230, 180)));
    }
    if game_state.is_rain_active {
        tags.push(("🌧️ LLUVIA", Color32::from_rgb(100, 200, 255)));
    }
    if game_state.is_particles_active || !game_state.burst_events.is_empty() {
        tags.push(("✨ PARTÍCULAS", Color32::from_rgb(220, 140, 255)));
    }
    if game_state.vignette_alpha > 0.05 {
        tags.push(("🌑 VIÑETA", Color32::from_rgb(180, 130, 255)));
    }
    if game_state.noise_alpha > 0.05 {
        tags.push(("📺 RUIDO", Color32::from_rgb(200, 220, 235)));
    }

    if !tags.is_empty() {
        let mut badge_pos = Pos2::new(viewport_rect.left() + 8.0, viewport_rect.top() + 8.0);
        for (tag_text, tag_color) in tags {
            let galley = painter.layout_no_wrap(
                tag_text.to_string(),
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
            let b_rect = Rect::from_min_size(badge_pos, vec2(galley.size().x + 12.0, 20.0));
            painter.rect_filled(
                b_rect,
                3.0,
                Color32::from_rgba_premultiplied(15, 20, 30, 220),
            );
            painter.rect_stroke(b_rect, 3.0, Stroke::new(1.0_f32, tag_color));
            painter.galley(b_rect.min + vec2(6.0, 3.0), galley, Color32::WHITE);
            badge_pos.x += b_rect.width() + 6.0;
        }
    }
}

// -----------------------------------------------------------------------------
// CapCut-style Multi-Track Effects Timeline
// -----------------------------------------------------------------------------
fn format_friendly_event_label(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower == "bg.flash" || lower.starts_with("bg.flash") || lower.starts_with("cam.flash") {
        "⚡ Flash".to_string()
    } else if lower == "bg.shake" || lower.starts_with("bg.shake") || lower.starts_with("cam.shake")
    {
        "Pulso de temblor".to_string()
    } else if lower == "bg.zoom" {
        "🔍 Zoom".to_string()
    } else if lower == "cam.bop" || lower == "bg.bop" {
        "🎵 Bop".to_string()
    } else if lower == "bg.strobe" {
        "💡 Strobe".to_string()
    } else if lower.starts_with("bg.color=") {
        "🎨 Color".to_string()
    } else if lower == "bg.rain.start" {
        "💧 Rain S".to_string()
    } else if lower == "bg.rain.stop" {
        "💧 Rain E".to_string()
    } else if lower == "bg.particles.start" {
        "✨ Part. S".to_string()
    } else if lower == "bg.particles.stop" {
        "✨ Part. E".to_string()
    } else if lower == "bg.particles.burst" {
        "✨ Burst".to_string()
    } else if lower.starts_with("bg.vignette.start") || lower.starts_with("cam.vignette.start") {
        "🌑 Vig. S".to_string()
    } else if lower == "bg.vignette.stop" || lower == "cam.vignette.stop" {
        "🌑 Vig. E".to_string()
    } else if lower.starts_with("bg.vignette") || lower.starts_with("cam.vignette") {
        "🌑 Viñeta".to_string()
    } else if lower.starts_with("bg.noise.start")
        || lower.starts_with("cam.noise.start")
        || lower.starts_with("bg.grain.start")
        || lower.starts_with("bg.static.start")
    {
        "📺 Ruido S".to_string()
    } else if lower == "bg.noise.stop"
        || lower == "cam.noise.stop"
        || lower == "bg.grain.stop"
        || lower == "bg.static.stop"
    {
        "📺 Ruido E".to_string()
    } else if lower.starts_with("bg.noise")
        || lower.starts_with("cam.noise")
        || lower.starts_with("bg.grain")
        || lower.starts_with("bg.static")
    {
        "📺 Ruido".to_string()
    } else if lower == "el.pulse" {
        "💓 Pulso".to_string()
    } else if lower == "el.flash" {
        "⚡ Flash El".to_string()
    } else if lower == "el.spin" {
        "🔄 Giro".to_string()
    } else if lower == "el.shake" {
        "📳 Shake El".to_string()
    } else if lower.starts_with("el.color=") {
        "🎨 El Color".to_string()
    } else if lower.starts_with("section ") {
        format!("🔖 {}", &name["section ".len()..])
    } else if name.chars().count() > 10 {
        format!("{}…", name.chars().take(9).collect::<String>())
    } else {
        name.to_string()
    }
}

// -----------------------------------------------------------------------------
// Effect Inspector
// -----------------------------------------------------------------------------
#[allow(dead_code)] // Retained for legacy batch tooling; the contextual inspector edits drafts.
fn render_effect_inspector(ui: &mut Ui, state: &mut AppState) {
    ui.heading("Inspector de Efectos");
    ui.separator();

    if state.selected_events.is_empty() {
        ui.label(
            egui::RichText::new("Selecciona un evento para editarlo.").color(COLOR_TEXT_MUTED),
        );
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Selección rápida:")
                .strong()
                .color(COLOR_TEXT_PRIMARY),
        );
        ui.add_space(4.0);

        let flash_count = state
            .document
            .events
            .iter()
            .filter(|e| e.event_name.starts_with("bg.flash"))
            .count();
        let shake_count = state
            .document
            .events
            .iter()
            .filter(|e| {
                e.event_name.starts_with("bg.shake") || e.event_name.starts_with("cam.shake")
            })
            .count();
        let total_count = state.document.events.len();

        if flash_count > 0 {
            if ui
                .button(format!("⚡ Tomar todos los Flash ({flash_count})"))
                .on_hover_text("Selecciona todos los eventos de tipo Flash en el nivel")
                .clicked()
            {
                state.selected_events.clear();
                for ev in &state.document.events {
                    if ev.event_name.starts_with("bg.flash") {
                        state.selected_events.insert(ev.id);
                    }
                }
                state.set_status(
                    format!("{flash_count} eventos Flash seleccionados."),
                    COLOR_SUCCESS,
                );
            }
        }

        if shake_count > 0 {
            if ui
                .button(format!("📳 Tomar todos los Temblor ({shake_count})"))
                .on_hover_text("Selecciona todos los eventos de tipo Temblor en el nivel")
                .clicked()
            {
                state.selected_events.clear();
                for ev in &state.document.events {
                    if ev.event_name.starts_with("bg.shake")
                        || ev.event_name.starts_with("cam.shake")
                    {
                        state.selected_events.insert(ev.id);
                    }
                }
                state.set_status(
                    format!("{shake_count} eventos de Temblor seleccionados."),
                    COLOR_SUCCESS,
                );
            }
        }

        let vignette_count = state
            .document
            .events
            .iter()
            .filter(|e| {
                e.event_name.starts_with("bg.vignette") || e.event_name.starts_with("cam.vignette")
            })
            .count();
        if vignette_count > 0 {
            if ui
                .button(format!("🌑 Tomar todas las Viñetas ({vignette_count})"))
                .on_hover_text("Selecciona todos los eventos de tipo Viñeta en el nivel")
                .clicked()
            {
                state.selected_events.clear();
                for ev in &state.document.events {
                    if ev.event_name.starts_with("bg.vignette")
                        || ev.event_name.starts_with("cam.vignette")
                    {
                        state.selected_events.insert(ev.id);
                    }
                }
                state.set_status(
                    format!("{vignette_count} eventos de Viñeta seleccionados."),
                    COLOR_SUCCESS,
                );
            }
        }

        let noise_count = state
            .document
            .events
            .iter()
            .filter(|e| {
                e.event_name.starts_with("bg.noise")
                    || e.event_name.starts_with("cam.noise")
                    || e.event_name.starts_with("bg.grain")
                    || e.event_name.starts_with("bg.static")
            })
            .count();
        if noise_count > 0 {
            if ui
                .button(format!("📺 Tomar todos los Ruido ({noise_count})"))
                .on_hover_text("Selecciona todos los eventos de tipo Ruido / Estática en el nivel")
                .clicked()
            {
                state.selected_events.clear();
                for ev in &state.document.events {
                    if ev.event_name.starts_with("bg.noise")
                        || ev.event_name.starts_with("cam.noise")
                        || ev.event_name.starts_with("bg.grain")
                        || ev.event_name.starts_with("bg.static")
                    {
                        state.selected_events.insert(ev.id);
                    }
                }
                state.set_status(
                    format!("{noise_count} eventos de Ruido seleccionados."),
                    COLOR_SUCCESS,
                );
            }
        }

        if total_count > 0 {
            if ui
                .button(format!("🌐 Tomar todos los eventos ({total_count})"))
                .clicked()
            {
                state.selected_events.clear();
                for ev in &state.document.events {
                    state.selected_events.insert(ev.id);
                }
                state.set_status(
                    format!("{total_count} eventos seleccionados."),
                    COLOR_SUCCESS,
                );
            }
        }

        return;
    }

    let count = state.selected_events.len();
    let primary_id = *state.selected_events.iter().next().unwrap();
    let maybe_ev = state
        .document
        .events
        .iter()
        .find(|e| e.id == primary_id)
        .cloned();

    let Some(ev) = maybe_ev else {
        state.selected_events.clear();
        return;
    };

    if count > 1 {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("⚡ Selección múltiple: {count} eventos"))
                    .strong()
                    .color(COLOR_ACCENT_TEAL),
            );
            if ui.button("Desmarcar").clicked() {
                state.selected_events.clear();
                return;
            }
        });
        ui.label(
            egui::RichText::new("Cualquier cambio se aplicará a todos los seleccionados.")
                .small()
                .color(COLOR_SUCCESS),
        );
        ui.add_space(4.0);

        if !state.effect_tracks.is_empty() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Pista (todos):").color(COLOR_TEXT_MUTED));
                let current_track_id = state.event_track_assignments.get(&ev.id).copied();
                let current_name = current_track_id
                    .and_then(|tid| state.effect_tracks.iter().find(|t| t.id == tid))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "Varias / Automática".to_string());

                let mut track_to_assign = None;
                egui::ComboBox::from_id_salt("inspector_track_select_multi")
                    .selected_text(current_name)
                    .show_ui(ui, |ui| {
                        for t in &state.effect_tracks {
                            let is_sel = Some(t.id) == current_track_id;
                            if ui.selectable_label(is_sel, &t.name).clicked() {
                                track_to_assign = Some((t.id, t.name.clone()));
                            }
                        }
                    });
                if let Some((tid, tname)) = track_to_assign {
                    for id in &state.selected_events {
                        state.event_track_assignments.insert(*id, tid);
                    }
                    state.set_status(
                        format!("Asignados {count} eventos a la pista {tname}"),
                        COLOR_SUCCESS,
                    );
                }
            });
        }
    } else {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("⚡ Tomar similares")
                .on_hover_text("Selecciona todos los eventos de este mismo tipo en el proyecto")
                .clicked()
            {
                let is_flash = ev.event_name.starts_with("bg.flash");
                let is_shake =
                    ev.event_name.starts_with("bg.shake") || ev.event_name.starts_with("cam.shake");
                let prefix = if is_flash {
                    "bg.flash"
                } else if is_shake {
                    "shake"
                } else {
                    ev.event_name.split('=').next().unwrap_or(&ev.event_name)
                };
                state.selected_events.clear();
                for e in &state.document.events {
                    let matches = if prefix == "shake" {
                        e.event_name.starts_with("bg.shake")
                            || e.event_name.starts_with("cam.shake")
                    } else {
                        e.event_name.starts_with(prefix)
                    };
                    if matches {
                        state.selected_events.insert(e.id);
                    }
                }
                let total = state.selected_events.len();
                state.set_status(
                    format!("{total} eventos similares seleccionados."),
                    COLOR_SUCCESS,
                );
            }

            if ui
                .button("📋 Tomar pista")
                .on_hover_text("Selecciona todos los eventos de esta misma pista")
                .clicked()
            {
                let current_track_id = state.event_track_assignments.get(&ev.id).copied();
                state.selected_events.clear();
                for e in &state.document.events {
                    let is_match = match current_track_id {
                        Some(tid) => state.event_track_assignments.get(&e.id).copied() == Some(tid),
                        None => state.event_track_assignments.get(&e.id).is_none(),
                    };
                    if is_match {
                        state.selected_events.insert(e.id);
                    }
                }
                let total = state.selected_events.len();
                state.set_status(
                    format!("{total} eventos seleccionados en la pista."),
                    COLOR_SUCCESS,
                );
            }
        });
        ui.add_space(4.0);

        ui.label(format!("Evento: {}", ev.event_name));
        let mut tick = ev.tick;
        ui.horizontal_wrapped(|ui| {
            ui.label("Tick:");
            ui.add(
                egui::DragValue::new(&mut tick)
                    .range(0..=i64::MAX)
                    .speed(1.0),
            );
        });
        ui.label(format!(
            "Tiempo: {:.3} s",
            state.timing.tick_to_seconds(ev.tick)
        ));

        // Track Assignment ComboBox
        if !state.effect_tracks.is_empty() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Pista asignada:").color(COLOR_TEXT_MUTED));
                let current_track_id = state.event_track_assignments.get(&ev.id).copied();
                let current_name = current_track_id
                    .and_then(|tid| state.effect_tracks.iter().find(|t| t.id == tid))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "Automática".to_string());

                egui::ComboBox::from_id_salt(format!("inspector_track_select_{}", ev.id))
                    .selected_text(current_name)
                    .show_ui(ui, |ui| {
                        for t in &state.effect_tracks {
                            let is_sel = Some(t.id) == current_track_id;
                            if ui.selectable_label(is_sel, &t.name).clicked() {
                                state.event_track_assignments.insert(ev.id, t.id);
                            }
                        }
                    });
            });
        }

        ui.add_space(8.0);

        let mut raw_name = ev.event_name.clone();
        ui.horizontal_wrapped(|ui| {
            ui.label("Nombre:");
            ui.add(egui::TextEdit::singleline(&mut raw_name).desired_width(ui.available_width()));
        });
        if tick != ev.tick || raw_name != ev.event_name {
            state.history.execute(
                Command::ModifyEvent {
                    id: ev.id,
                    old_tick: ev.tick,
                    old_name: ev.event_name.clone(),
                    new_tick: tick,
                    new_name: raw_name,
                },
                &mut state.document,
            );
        }

        if ui.button("Ir a este evento").clicked() {
            state.audio.seek(state.timing.tick_to_seconds(tick));
        }
    }

    ui.add_space(8.0);
    let cat = parse_event_string(&ev.event_name);
    match cat {
        EffectCategory::Background(BgEffect::Flash(mut cfg)) => {
            ui.label(
                egui::RichText::new("⚡ Configuración de Flash (Combinaciones / Multi-Color)")
                    .strong()
                    .color(COLOR_ACCENT_TEAL),
            );

            let mut changed = false;

            // Quick combination presets
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Presets de Combinación de Flash:")
                    .small()
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("⚡ Cyberpunk (Horiz)").clicked() {
                    cfg.color = Some("#00FFFF".to_string());
                    cfg.color2 = Some("#FF0055".to_string());
                    cfg.color3 = None;
                    cfg.mode = Some("gradient_h".to_string());
                    cfg.decay = Some("smooth".to_string());
                    changed = true;
                }
                if ui.small_button("🔥 Explosión Radial").clicked() {
                    cfg.color = Some("#FFEE55".to_string());
                    cfg.color2 = Some("#FF1133".to_string());
                    cfg.color3 = None;
                    cfg.mode = Some("radial".to_string());
                    cfg.decay = Some("exp".to_string());
                    changed = true;
                }
                if ui.small_button("🌈 Prisma Tricolor").clicked() {
                    cfg.color = Some("#00FFFF".to_string());
                    cfg.color2 = Some("#FFFFFF".to_string());
                    cfg.color3 = Some("#BB00FF".to_string());
                    cfg.mode = Some("prism".to_string());
                    cfg.decay = Some("smooth".to_string());
                    changed = true;
                }
                if ui.small_button("🌅 Horizonte (Vert)").clicked() {
                    cfg.color = Some("#7700FF".to_string());
                    cfg.color2 = Some("#FF6600".to_string());
                    cfg.color3 = None;
                    cfg.mode = Some("gradient_v".to_string());
                    cfg.decay = Some("smooth".to_string());
                    changed = true;
                }
                if ui.small_button("🌗 Pantalla Dividida").clicked() {
                    cfg.color = Some("#00E5FF".to_string());
                    cfg.color2 = Some("#FF0066".to_string());
                    cfg.color3 = None;
                    cfg.mode = Some("split".to_string());
                    cfg.decay = Some("smooth".to_string());
                    changed = true;
                }
                if ui.small_button("📊 Franjas Neón").clicked() {
                    cfg.color = Some("#00FFAA".to_string());
                    cfg.color2 = Some("#220044".to_string());
                    cfg.color3 = None;
                    cfg.mode = Some("bars".to_string());
                    cfg.decay = Some("smooth".to_string());
                    changed = true;
                }
                if ui.small_button("💥 Doble Impacto").clicked() {
                    cfg.color = Some("#FFFFFF".to_string());
                    cfg.color2 = Some("#00D2FF".to_string());
                    cfg.color3 = None;
                    cfg.mode = Some("fade".to_string());
                    cfg.decay = Some("double".to_string());
                    changed = true;
                }
                if ui.small_button("🚨 Strobe Tricolor").clicked() {
                    cfg.color = Some("#FF0044".to_string());
                    cfg.color2 = Some("#FFFFFF".to_string());
                    cfg.color3 = Some("#00E5FF".to_string());
                    cfg.mode = Some("strobe".to_string());
                    cfg.speed = Some(24.0);
                    cfg.decay = Some("linear".to_string());
                    changed = true;
                }
            });

            ui.add_space(4.0);
            let mut c1 = cfg.color.clone().unwrap_or_else(|| "#FFFFFF".to_string());
            ui.horizontal(|ui| {
                ui.label("Color 1 (Primario):");
                if ui
                    .add(egui::TextEdit::singleline(&mut c1).desired_width(100.0))
                    .changed()
                {
                    cfg.color = Some(c1);
                    changed = true;
                }
            });

            let mut has_c2 = cfg.color2.is_some();
            if ui
                .checkbox(&mut has_c2, "Activar combinación (Color 2)")
                .changed()
            {
                if has_c2 {
                    cfg.color2 = Some("#00FFFF".to_string());
                    if cfg.mode.is_none() {
                        cfg.mode = Some("fade".to_string());
                    }
                } else {
                    cfg.color2 = None;
                    cfg.color3 = None;
                }
                changed = true;
            }

            if let Some(ref mut c2) = cfg.color2 {
                ui.horizontal(|ui| {
                    ui.label("Color 2 (Combinado):");
                    if ui
                        .add(egui::TextEdit::singleline(c2).desired_width(100.0))
                        .changed()
                    {
                        changed = true;
                    }
                });
            }

            if cfg.color2.is_some() {
                let mut has_c3 = cfg.color3.is_some();
                if ui
                    .checkbox(&mut has_c3, "Activar 3er Color (Tricolor / Prisma)")
                    .changed()
                {
                    if has_c3 {
                        cfg.color3 = Some("#FF0055".to_string());
                    } else {
                        cfg.color3 = None;
                    }
                    changed = true;
                }

                if let Some(ref mut c3) = cfg.color3 {
                    ui.horizontal(|ui| {
                        ui.label("Color 3 (Terciario):");
                        if ui
                            .add(egui::TextEdit::singleline(c3).desired_width(100.0))
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }

                let mode = cfg.mode.clone().unwrap_or_else(|| "fade".to_string());
                ui.horizontal(|ui| {
                    ui.label("Modo de combinación:");
                    egui::ComboBox::from_id_salt(format!("flash_mode_{}", ev.id))
                        .selected_text(match mode.as_str() {
                            "wave" => "Onda Ida y Vuelta (1 ↔ 2)",
                            "strobe" => "Alternado Rápido (Strobe)",
                            "tricolor" => "Secuencia Tricolor (1 → 2 → 3)",
                            "black" => "Impacto Rápido a Color 2",
                            "gradient_v" => "Degradado Vertical (Arriba 1 + Abajo 2)",
                            "gradient_h" => "Degradado Horizontal (Izq 1 + Der 2)",
                            "diagonal" => "Corte Diagonal (Sup-Izq 1 ◢ Inf-Der 2)",
                            "radial" => "Explosión Radial (Centro 1 + Bordes 2)",
                            "split" => "Pantalla Dividida (Mitad Izq 1 | Der 2)",
                            "bars" => "Franjas Alternadas (Rayas 1 + 2)",
                            "prism" => "Prisma 3 Zonas (Izq 1 + Centro 2 + Der 3)",
                            _ => "Transición en el tiempo (Fade)",
                        })
                        .show_ui(ui, |ui| {
                            for (val, label) in [
                                ("fade", "Transición en el tiempo (Fade)"),
                                ("wave", "Onda Ida y Vuelta (1 ↔ 2)"),
                                ("strobe", "Alternado Rápido (Strobe)"),
                                ("tricolor", "Secuencia Tricolor (1 → 2 → 3)"),
                                ("black", "Impacto Rápido a Color 2"),
                                ("gradient_v", "Degradado Vertical (Arriba 1 + Abajo 2)"),
                                ("gradient_h", "Degradado Horizontal (Izq 1 + Der 2)"),
                                ("diagonal", "Corte Diagonal (Sup-Izq 1 ◢ Inf-Der 2)"),
                                ("radial", "Explosión Radial (Centro 1 + Bordes 2)"),
                                ("split", "Pantalla Dividida (Mitad Izq 1 | Der 2)"),
                                ("bars", "Franjas Alternadas (Rayas 1 + 2)"),
                                ("prism", "Prisma 3 Zonas (Izq 1 + Centro 2 + Der 3)"),
                            ] {
                                if ui.selectable_label(mode == val, label).clicked() {
                                    cfg.mode = Some(val.to_string());
                                    if val == "prism" && cfg.color3.is_none() {
                                        cfg.color3 = Some("#FF0055".to_string());
                                    }
                                    changed = true;
                                }
                            }
                        });
                });

                if matches!(mode.as_str(), "strobe" | "wave") {
                    let mut speed = cfg.speed.unwrap_or(20.0);
                    ui.horizontal(|ui| {
                        ui.label("Velocidad / Frecuencia:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut speed)
                                    .range(2.0..=60.0)
                                    .speed(0.5)
                                    .suffix(" Hz"),
                            )
                            .changed()
                        {
                            cfg.speed = Some(speed);
                            changed = true;
                        }
                    });
                }
            }

            let mut dur = cfg.duration.unwrap_or(0.30);
            ui.horizontal(|ui| {
                ui.label("Duración (segundos):");
                if ui
                    .add(egui::DragValue::new(&mut dur).range(0.02..=5.0).speed(0.01))
                    .changed()
                {
                    cfg.duration = Some(dur);
                    changed = true;
                }
            });

            let mut alpha = cfg.alpha.unwrap_or(0.95);
            ui.horizontal(|ui| {
                ui.label("Opacidad máxima:");
                if ui
                    .add(
                        egui::DragValue::new(&mut alpha)
                            .range(0.05..=1.0)
                            .speed(0.01),
                    )
                    .changed()
                {
                    cfg.alpha = Some(alpha);
                    changed = true;
                }
            });

            let decay = cfg.decay.clone().unwrap_or_else(|| "smooth".to_string());
            ui.horizontal(|ui| {
                ui.label("Curva de impacto:");
                egui::ComboBox::from_id_salt(format!("flash_decay_{}", ev.id))
                    .selected_text(match decay.as_str() {
                        "linear" => "Lineal",
                        "exponential" | "exp" => "Exponencial (Impacto seco)",
                        "double" => "Doble Impacto (2 destellos)",
                        "triple" => "Triple Impacto (3 destellos)",
                        "swell" => "Subida y Caída (Crescendo)",
                        _ => "Suave (Smooth)",
                    })
                    .show_ui(ui, |ui| {
                        for (val, label) in [
                            ("smooth", "Suave (Smooth)"),
                            ("linear", "Lineal"),
                            ("exp", "Exponencial (Impacto seco)"),
                            ("double", "Doble Impacto (2 destellos)"),
                            ("triple", "Triple Impacto (3 destellos)"),
                            ("swell", "Subida y Caída (Crescendo)"),
                        ] {
                            let is_sel = decay == val || (val == "exp" && decay == "exponential");
                            if ui.selectable_label(is_sel, label).clicked() {
                                cfg.decay = Some(val.to_string());
                                changed = true;
                            }
                        }
                    });
            });

            // 1-click Combo with other effects at the exact same tick
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("Combinar con otro efecto en este mismo instante:")
                    .small()
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .small_button("➕ + Temblor (Shake)")
                    .on_hover_text("Añade un bg.shake sincronizado en el mismo tick de este Flash")
                    .clicked()
                {
                    add_event(state, ev.tick, "bg.shake");
                }
                if ui
                    .small_button("➕ + Zoom")
                    .on_hover_text("Añade un bg.zoom sincronizado en el mismo tick de este Flash")
                    .clicked()
                {
                    add_event(state, ev.tick, "bg.zoom");
                }
                if ui
                    .small_button("➕ + Bop Cámara")
                    .on_hover_text("Añade un cam.bop sincronizado en el mismo tick de este Flash")
                    .clicked()
                {
                    add_event(state, ev.tick, "cam.bop");
                }
                if ui
                    .small_button("➕ + Burst Partículas")
                    .on_hover_text("Añade un bg.particles.burst en el mismo tick de este Flash")
                    .clicked()
                {
                    add_event(state, ev.tick, "bg.particles.burst");
                }
            });

            if changed {
                let new_name = cfg.format_event();
                if count > 1 {
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        if state.selected_events.contains(&e.id)
                            && e.event_name.starts_with("bg.flash")
                        {
                            if e.event_name != new_name {
                                cmds.push(Command::ModifyEvent {
                                    id: e.id,
                                    old_tick: e.tick,
                                    old_name: e.event_name.clone(),
                                    new_tick: e.tick,
                                    new_name: new_name.clone(),
                                });
                            }
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos Flash."),
                            COLOR_SUCCESS,
                        );
                    }
                } else if new_name != ev.event_name {
                    state.history.execute(
                        Command::ModifyEvent {
                            id: ev.id,
                            old_tick: ev.tick,
                            old_name: ev.event_name.clone(),
                            new_tick: ev.tick,
                            new_name,
                        },
                        &mut state.document,
                    );
                }
            }

            // Batch action buttons for Flash
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Aplicar a todos en 1 clic:")
                    .small()
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("⚡ Aplicar a toda la pista")
                    .on_hover_text(
                        "Aplica estos mismos colores y parámetros a todos los Flash de esta pista",
                    )
                    .clicked()
                {
                    let current_track_id = state.event_track_assignments.get(&ev.id).copied();
                    let target_name = cfg.format_event();
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        let in_track = match current_track_id {
                            Some(tid) => {
                                state.event_track_assignments.get(&e.id).copied() == Some(tid)
                            }
                            None => state.event_track_assignments.get(&e.id).is_none(),
                        };
                        if in_track
                            && e.event_name.starts_with("bg.flash")
                            && e.event_name != target_name
                        {
                            cmds.push(Command::ModifyEvent {
                                id: e.id,
                                old_tick: e.tick,
                                old_name: e.event_name.clone(),
                                new_tick: e.tick,
                                new_name: target_name.clone(),
                            });
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos Flash de la pista."),
                            COLOR_SUCCESS,
                        );
                    } else {
                        state.set_status(
                            "Todos los Flash de la pista ya tienen esta configuración.",
                            COLOR_TEXT_MUTED,
                        );
                    }
                }

                if ui
                    .button("⚡ Aplicar a TODOS del nivel")
                    .on_hover_text(
                        "Aplica estos mismos colores y parámetros a TODOS los Flash del nivel",
                    )
                    .clicked()
                {
                    let target_name = cfg.format_event();
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        if e.event_name.starts_with("bg.flash") && e.event_name != target_name {
                            cmds.push(Command::ModifyEvent {
                                id: e.id,
                                old_tick: e.tick,
                                old_name: e.event_name.clone(),
                                new_tick: e.tick,
                                new_name: target_name.clone(),
                            });
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos Flash del nivel."),
                            COLOR_SUCCESS,
                        );
                    } else {
                        state.set_status(
                            "Todos los Flash del nivel ya tienen esta configuración.",
                            COLOR_TEXT_MUTED,
                        );
                    }
                }
            });
        }
        EffectCategory::Background(BgEffect::Shake(mut cfg)) => {
            ui.label(
                egui::RichText::new("📳 Configuración de Temblor (Shake Rework)")
                    .strong()
                    .color(COLOR_ACCENT_TEAL),
            );

            let mut changed = false;

            let mut intensity = cfg.intensity.unwrap_or(1.0);
            ui.horizontal(|ui| {
                ui.label("Intensidad / Fuerza:");
                if ui
                    .add(
                        egui::DragValue::new(&mut intensity)
                            .range(0.1..=10.0)
                            .speed(0.05),
                    )
                    .changed()
                {
                    cfg.intensity = Some(intensity);
                    changed = true;
                }
            });

            let mut dur = cfg.duration.unwrap_or(0.35);
            ui.horizontal(|ui| {
                ui.label("Duración (segundos):");
                if ui
                    .add(egui::DragValue::new(&mut dur).range(0.05..=5.0).speed(0.01))
                    .changed()
                {
                    cfg.duration = Some(dur);
                    changed = true;
                }
            });

            let mut freq = cfg.frequency.unwrap_or(30.0);
            ui.horizontal(|ui| {
                ui.label("Frecuencia (Hz):");
                if ui
                    .add(egui::DragValue::new(&mut freq).range(5.0..=60.0).speed(1.0))
                    .changed()
                {
                    cfg.frequency = Some(freq);
                    changed = true;
                }
            });

            let axis = cfg.axis.clone().unwrap_or_else(|| "xy".to_string());
            ui.horizontal(|ui| {
                ui.label("Ejes de sacudida:");
                egui::ComboBox::from_id_salt(format!("shake_axis_{}", ev.id))
                    .selected_text(match axis.as_str() {
                        "x" | "horizontal" => "Horizontal (X)",
                        "y" | "vertical" => "Vertical (Y)",
                        "rot" | "rotation" | "tilt" => "Inclinación / Rotación (Z)",
                        "all" => "Completo (XY + Rotación)",
                        _ => "Ambos (XY)",
                    })
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(axis == "xy", "Ambos (XY)").clicked() {
                            cfg.axis = Some("xy".to_string());
                            changed = true;
                        }
                        if ui.selectable_label(axis == "x", "Horizontal (X)").clicked() {
                            cfg.axis = Some("x".to_string());
                            changed = true;
                        }
                        if ui.selectable_label(axis == "y", "Vertical (Y)").clicked() {
                            cfg.axis = Some("y".to_string());
                            changed = true;
                        }
                        if ui
                            .selectable_label(axis == "rot", "Inclinación / Rotación (Z)")
                            .clicked()
                        {
                            cfg.axis = Some("rot".to_string());
                            changed = true;
                        }
                        if ui
                            .selectable_label(axis == "all", "Completo (XY + Rotación)")
                            .clicked()
                        {
                            cfg.axis = Some("all".to_string());
                            changed = true;
                        }
                    });
            });

            let decay = cfg.decay.clone().unwrap_or_else(|| "linear".to_string());
            ui.horizontal(|ui| {
                ui.label("Curva de amortiguación:");
                egui::ComboBox::from_id_salt(format!("shake_decay_{}", ev.id))
                    .selected_text(match decay.as_str() {
                        "smooth" => "Suave (Smooth)",
                        "exponential" | "exp" => "Exponencial",
                        "none" | "constant" => "Constante (Sin caída)",
                        _ => "Lineal",
                    })
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(decay == "linear", "Lineal").clicked() {
                            cfg.decay = Some("linear".to_string());
                            changed = true;
                        }
                        if ui
                            .selectable_label(decay == "smooth", "Suave (Smooth)")
                            .clicked()
                        {
                            cfg.decay = Some("smooth".to_string());
                            changed = true;
                        }
                        if ui
                            .selectable_label(
                                decay == "exponential" || decay == "exp",
                                "Exponencial",
                            )
                            .clicked()
                        {
                            cfg.decay = Some("exp".to_string());
                            changed = true;
                        }
                        if ui
                            .selectable_label(
                                decay == "none" || decay == "constant",
                                "Constante (Sin caída)",
                            )
                            .clicked()
                        {
                            cfg.decay = Some("none".to_string());
                            changed = true;
                        }
                    });
            });

            if changed {
                let new_name = cfg.format_event();
                if count > 1 {
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        let is_shake = e.event_name.starts_with("bg.shake")
                            || e.event_name.starts_with("cam.shake");
                        if state.selected_events.contains(&e.id) && is_shake {
                            if e.event_name != new_name {
                                cmds.push(Command::ModifyEvent {
                                    id: e.id,
                                    old_tick: e.tick,
                                    old_name: e.event_name.clone(),
                                    new_tick: e.tick,
                                    new_name: new_name.clone(),
                                });
                            }
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos de Temblor."),
                            COLOR_SUCCESS,
                        );
                    }
                } else if new_name != ev.event_name {
                    state.history.execute(
                        Command::ModifyEvent {
                            id: ev.id,
                            old_tick: ev.tick,
                            old_name: ev.event_name.clone(),
                            new_tick: ev.tick,
                            new_name,
                        },
                        &mut state.document,
                    );
                }
            }

            // Batch action buttons for Shake
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Aplicar a todos en 1 clic:")
                    .small()
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("📳 Aplicar a toda la pista")
                    .on_hover_text(
                        "Aplica estos mismos parámetros a todos los Temblor de esta pista",
                    )
                    .clicked()
                {
                    let current_track_id = state.event_track_assignments.get(&ev.id).copied();
                    let target_name = cfg.format_event();
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        let in_track = match current_track_id {
                            Some(tid) => {
                                state.event_track_assignments.get(&e.id).copied() == Some(tid)
                            }
                            None => state.event_track_assignments.get(&e.id).is_none(),
                        };
                        let is_shake = e.event_name.starts_with("bg.shake")
                            || e.event_name.starts_with("cam.shake");
                        if in_track && is_shake && e.event_name != target_name {
                            cmds.push(Command::ModifyEvent {
                                id: e.id,
                                old_tick: e.tick,
                                old_name: e.event_name.clone(),
                                new_tick: e.tick,
                                new_name: target_name.clone(),
                            });
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos de Temblor de la pista."),
                            COLOR_SUCCESS,
                        );
                    } else {
                        state.set_status(
                            "Todos los Temblor de la pista ya tienen esta configuración.",
                            COLOR_TEXT_MUTED,
                        );
                    }
                }

                if ui
                    .button("📳 Aplicar a TODOS del nivel")
                    .on_hover_text("Aplica estos mismos parámetros a TODOS los Temblor del nivel")
                    .clicked()
                {
                    let target_name = cfg.format_event();
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        let is_shake = e.event_name.starts_with("bg.shake")
                            || e.event_name.starts_with("cam.shake");
                        if is_shake && e.event_name != target_name {
                            cmds.push(Command::ModifyEvent {
                                id: e.id,
                                old_tick: e.tick,
                                old_name: e.event_name.clone(),
                                new_tick: e.tick,
                                new_name: target_name.clone(),
                            });
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos de Temblor del nivel."),
                            COLOR_SUCCESS,
                        );
                    } else {
                        state.set_status(
                            "Todos los Temblor del nivel ya tienen esta configuración.",
                            COLOR_TEXT_MUTED,
                        );
                    }
                }
            });
        }
        EffectCategory::Background(BgEffect::Vignette(mut cfg))
        | EffectCategory::Background(BgEffect::VignetteStart(mut cfg)) => {
            let mut is_start = ev.event_name.starts_with("bg.vignette.start")
                || ev.event_name.starts_with("cam.vignette.start");
            ui.label(
                egui::RichText::new(if is_start {
                    "🌑 Configuración de Viñeta (Nivel / Continua)"
                } else {
                    "🌑 Configuración de Viñeta (Por Duración)"
                })
                .strong()
                .color(COLOR_ACCENT_TEAL),
            );

            let mut changed = false;
            let mut move_to_start_of_level = false;

            if ui
                .checkbox(
                    &mut is_start,
                    "Mantener activa a lo largo del nivel (sin límite de tiempo)",
                )
                .changed()
            {
                if is_start {
                    cfg.duration = None;
                    cfg.decay = None;
                } else if cfg.duration.is_none() {
                    cfg.duration = Some(30.0);
                }
                changed = true;
            }

            if ui
                .button("📌 Fijar desde 0:00 en TODO el nivel")
                .on_hover_text("Coloca la viñeta en el inicio (tick 0) y la mantiene activa durante toda la canción")
                .clicked()
            {
                is_start = true;
                cfg.duration = None;
                cfg.decay = None;
                move_to_start_of_level = true;
                changed = true;
            }

            let mut intensity = cfg.intensity.unwrap_or(0.85);
            ui.horizontal(|ui| {
                ui.label("Intensidad (Opacidad):");
                if ui
                    .add(
                        egui::DragValue::new(&mut intensity)
                            .range(0.05..=1.0)
                            .speed(0.01),
                    )
                    .changed()
                {
                    cfg.intensity = Some(intensity);
                    changed = true;
                }
            });

            if !is_start {
                let mut dur = cfg.duration.unwrap_or(30.0);
                ui.horizontal(|ui| {
                    ui.label("Duración (segundos):");
                    if ui
                        .add(
                            egui::DragValue::new(&mut dur)
                                .range(0.05..=3600.0)
                                .speed(0.5)
                                .suffix(" s"),
                        )
                        .changed()
                    {
                        cfg.duration = Some(dur);
                        changed = true;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Duración rápida:")
                            .small()
                            .color(COLOR_TEXT_MUTED),
                    );
                    for (label, secs) in [
                        ("15s", 15.0_f32),
                        ("30s", 30.0),
                        ("60s", 60.0),
                        ("120s", 120.0),
                        ("Toda la canción", state.audio.duration_seconds.max(180.0)),
                    ] {
                        if ui.small_button(label).clicked() {
                            cfg.duration = Some(secs);
                            changed = true;
                        }
                    }
                });
            }

            let mut color = cfg.color.clone().unwrap_or_else(|| "#000000".to_string());
            ui.horizontal(|ui| {
                ui.label("Color (#HEX):");
                if ui
                    .add(egui::TextEdit::singleline(&mut color).desired_width(100.0))
                    .changed()
                {
                    cfg.color = Some(color);
                    changed = true;
                }
            });

            let mut smoothness = cfg.smoothness.unwrap_or(0.5);
            ui.horizontal(|ui| {
                ui.label("Suavidad radial:");
                if ui
                    .add(
                        egui::DragValue::new(&mut smoothness)
                            .range(0.1..=1.0)
                            .speed(0.02),
                    )
                    .changed()
                {
                    cfg.smoothness = Some(smoothness);
                    changed = true;
                }
            });

            if !is_start {
                let decay = cfg.decay.clone().unwrap_or_else(|| "smooth".to_string());
                ui.horizontal(|ui| {
                    ui.label("Curva de caída:");
                    egui::ComboBox::from_id_salt(format!("vignette_decay_{}", ev.id))
                        .selected_text(match decay.as_str() {
                            "linear" => "Lineal",
                            "exponential" | "exp" => "Exponencial",
                            _ => "Suave (Smooth)",
                        })
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(decay == "smooth", "Suave (Smooth)")
                                .clicked()
                            {
                                cfg.decay = Some("smooth".to_string());
                                changed = true;
                            }
                            if ui.selectable_label(decay == "linear", "Lineal").clicked() {
                                cfg.decay = Some("linear".to_string());
                                changed = true;
                            }
                            if ui
                                .selectable_label(
                                    decay == "exponential" || decay == "exp",
                                    "Exponencial",
                                )
                                .clicked()
                            {
                                cfg.decay = Some("exp".to_string());
                                changed = true;
                            }
                        });
                });
            }

            if changed {
                let prefix = if is_start {
                    "bg.vignette.start"
                } else {
                    "bg.vignette"
                };
                let new_name = cfg.format_event_with_prefix(prefix);
                let target_tick = if move_to_start_of_level { 0 } else { ev.tick };
                if count > 1 && !move_to_start_of_level {
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        let matches = (e.event_name.starts_with("bg.vignette")
                            || e.event_name.starts_with("cam.vignette"))
                            && !e.event_name.contains(".stop");
                        if state.selected_events.contains(&e.id)
                            && matches
                            && e.event_name != new_name
                        {
                            cmds.push(Command::ModifyEvent {
                                id: e.id,
                                old_tick: e.tick,
                                old_name: e.event_name.clone(),
                                new_tick: e.tick,
                                new_name: new_name.clone(),
                            });
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos de Viñeta."),
                            COLOR_SUCCESS,
                        );
                    }
                } else if new_name != ev.event_name || target_tick != ev.tick {
                    state.history.execute(
                        Command::ModifyEvent {
                            id: ev.id,
                            old_tick: ev.tick,
                            old_name: ev.event_name.clone(),
                            new_tick: target_tick,
                            new_name,
                        },
                        &mut state.document,
                    );
                }
            }
        }
        EffectCategory::Background(BgEffect::Noise(mut cfg))
        | EffectCategory::Background(BgEffect::NoiseStart(mut cfg)) => {
            let mut is_start = ev.event_name.starts_with("bg.noise.start")
                || ev.event_name.starts_with("cam.noise.start")
                || ev.event_name.starts_with("bg.grain.start")
                || ev.event_name.starts_with("bg.static.start");
            ui.label(
                egui::RichText::new(if is_start {
                    "📺 Configuración de Ruido (Nivel / Continuo)"
                } else {
                    "📺 Configuración de Ruido / Estática (Por Duración)"
                })
                .strong()
                .color(COLOR_ACCENT_TEAL),
            );

            let mut changed = false;
            let mut move_to_start_of_level = false;

            if ui
                .checkbox(
                    &mut is_start,
                    "Mantener activo a lo largo del nivel (sin límite de tiempo)",
                )
                .changed()
            {
                if is_start {
                    cfg.duration = None;
                    cfg.decay = None;
                } else if cfg.duration.is_none() {
                    cfg.duration = Some(30.0);
                }
                changed = true;
            }

            if ui
                .button("📌 Fijar desde 0:00 en TODO el nivel")
                .on_hover_text("Coloca el ruido/estática en el inicio (tick 0), limpia paradas y lo mantiene activo durante toda la canción")
                .clicked()
            {
                is_start = true;
                cfg.duration = None;
                cfg.decay = None;
                move_to_start_of_level = true;
                changed = true;
            }

            // Quick style & combination presets
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Presets de Estilo y Combinación:")
                    .small()
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("🎬 Película Sutil").clicked() {
                    cfg.mode = Some("grain".to_string());
                    cfg.intensity = Some(0.15);
                    cfg.density = Some(0.32);
                    cfg.scale = Some(0.85);
                    cfg.speed = Some(18.0);
                    cfg.bands = Some(0.0);
                    cfg.color = Some("#FFFFFF".to_string());
                    cfg.color2 = None;
                    changed = true;
                }
                if ui.small_button("📺 TV Retro").clicked() {
                    cfg.mode = Some("static".to_string());
                    cfg.intensity = Some(0.24);
                    cfg.density = Some(0.45);
                    cfg.scale = Some(1.15);
                    cfg.speed = Some(24.0);
                    cfg.bands = Some(0.45);
                    cfg.color = Some("#FFFFFF".to_string());
                    cfg.color2 = None;
                    changed = true;
                }
                if ui.small_button("📼 VHS / Scanlines").clicked() {
                    cfg.mode = Some("scanlines".to_string());
                    cfg.intensity = Some(0.26);
                    cfg.density = Some(0.35);
                    cfg.scale = Some(1.0);
                    cfg.speed = Some(16.0);
                    cfg.bands = Some(0.80);
                    cfg.color = Some("#E8F4FA".to_string());
                    cfg.color2 = Some("#000000".to_string());
                    cfg.blend = Some("bands".to_string());
                    changed = true;
                }
                if ui.small_button("🌌 Bicolor Neón").clicked() {
                    cfg.mode = Some("combined".to_string());
                    cfg.intensity = Some(0.28);
                    cfg.density = Some(0.45);
                    cfg.scale = Some(1.10);
                    cfg.speed = Some(24.0);
                    cfg.bands = Some(0.45);
                    cfg.color = Some("#00FFFF".to_string());
                    cfg.color2 = Some("#FF0055".to_string());
                    cfg.blend = Some("mix".to_string());
                    changed = true;
                }
                if ui.small_button("⚡ Glitch Digital").clicked() {
                    cfg.mode = Some("glitch".to_string());
                    cfg.intensity = Some(0.32);
                    cfg.density = Some(0.50);
                    cfg.scale = Some(1.80);
                    cfg.speed = Some(30.0);
                    cfg.bands = Some(0.75);
                    cfg.color = Some("#00FFCC".to_string());
                    cfg.color2 = Some("#FF2266".to_string());
                    cfg.blend = Some("alternate".to_string());
                    changed = true;
                }
            });

            ui.add_space(4.0);
            let mut intensity = cfg.intensity.unwrap_or(0.22);
            ui.horizontal(|ui| {
                ui.label("Intensidad (Opacidad):");
                if ui
                    .add(
                        egui::DragValue::new(&mut intensity)
                            .range(0.01..=1.0)
                            .speed(0.01),
                    )
                    .changed()
                {
                    cfg.intensity = Some(intensity);
                    changed = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Nivel:")
                        .small()
                        .color(COLOR_TEXT_MUTED),
                );
                for (label, val) in [
                    ("5%", 0.05_f32),
                    ("12%", 0.12),
                    ("22%", 0.22),
                    ("35%", 0.35),
                    ("60%", 0.60),
                ] {
                    if ui.small_button(label).clicked() {
                        cfg.intensity = Some(val);
                        changed = true;
                    }
                }
            });

            let mut density = cfg.density.unwrap_or(0.45);
            ui.horizontal(|ui| {
                ui.label("Densidad de grano:");
                if ui
                    .add(
                        egui::DragValue::new(&mut density)
                            .range(0.05..=1.0)
                            .speed(0.01),
                    )
                    .changed()
                {
                    cfg.density = Some(density);
                    changed = true;
                }
            });

            let mut scale = cfg.scale.unwrap_or(1.0);
            ui.horizontal(|ui| {
                ui.label("Tamaño / Escala:");
                if ui
                    .add(
                        egui::DragValue::new(&mut scale)
                            .range(0.25..=4.0)
                            .speed(0.05)
                            .suffix("x"),
                    )
                    .changed()
                {
                    cfg.scale = Some(scale);
                    changed = true;
                }
            });

            let mut speed = cfg.speed.unwrap_or(24.0);
            ui.horizontal(|ui| {
                ui.label("Velocidad (FPS):");
                if ui
                    .add(
                        egui::DragValue::new(&mut speed)
                            .range(0.0..=60.0)
                            .speed(1.0)
                            .suffix(" fps"),
                    )
                    .changed()
                {
                    cfg.speed = Some(speed);
                    changed = true;
                }
            });

            if !is_start {
                let mut dur = cfg.duration.unwrap_or(30.0);
                ui.horizontal(|ui| {
                    ui.label("Duración (segundos):");
                    if ui
                        .add(
                            egui::DragValue::new(&mut dur)
                                .range(0.05..=3600.0)
                                .speed(0.5)
                                .suffix(" s"),
                        )
                        .changed()
                    {
                        cfg.duration = Some(dur);
                        changed = true;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Duración rápida:")
                            .small()
                            .color(COLOR_TEXT_MUTED),
                    );
                    for (label, secs) in [
                        ("15s", 15.0_f32),
                        ("30s", 30.0),
                        ("60s", 60.0),
                        ("120s", 120.0),
                        ("Toda la canción", state.audio.duration_seconds.max(180.0)),
                    ] {
                        if ui.small_button(label).clicked() {
                            cfg.duration = Some(secs);
                            changed = true;
                        }
                    }
                });
            }

            let mode = cfg.mode.clone().unwrap_or_else(|| "static".to_string());
            ui.horizontal(|ui| {
                ui.label("Modo de ruido:");
                egui::ComboBox::from_id_salt(format!("noise_mode_{}", ev.id))
                    .selected_text(match mode.as_str() {
                        "grain" => "Grano Fino (Película / Film)",
                        "scanlines" => "Líneas CRT / VHS (Scanlines)",
                        "glitch" => "Glitch Digital (Bloques / Cortes)",
                        "combined" => "Combinado Total (Grano + TV + Glitch)",
                        _ => "Estática TV (Bandas + Ruido)",
                    })
                    .show_ui(ui, |ui| {
                        for (val, label) in [
                            ("static", "Estática TV (Bandas + Ruido)"),
                            ("grain", "Grano Fino (Película / Film)"),
                            ("scanlines", "Líneas CRT / VHS (Scanlines)"),
                            ("glitch", "Glitch Digital (Bloques / Cortes)"),
                            ("combined", "Combinado Total (Grano + TV + Glitch)"),
                        ] {
                            if ui.selectable_label(mode == val, label).clicked() {
                                cfg.mode = Some(val.to_string());
                                changed = true;
                            }
                        }
                    });
            });

            let default_bands = match mode.as_str() {
                "grain" => 0.0,
                "scanlines" => 0.75,
                "combined" => 0.55,
                "glitch" => 0.65,
                _ => 0.40,
            };
            let mut bands = cfg.bands.unwrap_or(default_bands);
            ui.horizontal(|ui| {
                ui.label("Bandas / Líneas TV:");
                if ui
                    .add(
                        egui::DragValue::new(&mut bands)
                            .range(0.0..=1.0)
                            .speed(0.02),
                    )
                    .on_hover_text(
                        "Combina bandas de interferencia o líneas de escaneo CRT con el grano",
                    )
                    .changed()
                {
                    cfg.bands = Some(bands);
                    changed = true;
                }
            });

            let mut color = cfg.color.clone().unwrap_or_else(|| "#FFFFFF".to_string());
            ui.horizontal(|ui| {
                ui.label("Color 1 (#HEX):");
                if ui
                    .add(egui::TextEdit::singleline(&mut color).desired_width(90.0))
                    .changed()
                {
                    cfg.color = Some(color);
                    changed = true;
                }
            });

            let mut has_c2 = cfg.color2.is_some();
            if ui
                .checkbox(&mut has_c2, "Activar combinación (Color 2)")
                .changed()
            {
                if has_c2 {
                    cfg.color2 = Some("#00FFFF".to_string());
                    if cfg.blend.is_none() {
                        cfg.blend = Some("mix".to_string());
                    }
                } else {
                    cfg.color2 = None;
                    cfg.blend = None;
                }
                changed = true;
            }

            if let Some(ref mut c2) = cfg.color2 {
                ui.horizontal(|ui| {
                    ui.label("Color 2 (Combinado):");
                    if ui
                        .add(egui::TextEdit::singleline(c2).desired_width(90.0))
                        .changed()
                    {
                        changed = true;
                    }
                });

                let blend = cfg.blend.clone().unwrap_or_else(|| "mix".to_string());
                ui.horizontal(|ui| {
                    ui.label("Modo de mezcla:");
                    egui::ComboBox::from_id_salt(format!("noise_blend_{}", ev.id))
                        .selected_text(match blend.as_str() {
                            "bands" => "Grano (Color 1) + Bandas (Color 2)",
                            "alternate" | "strobe" => "Alternado rápido (Strobe 1 ↔ 2)",
                            "pulse" | "fade" => "Pulso suave (Transición 1 ↔ 2)",
                            _ => "Grano Bicolor (Simultáneo 1 + 2)",
                        })
                        .show_ui(ui, |ui| {
                            for (val, label) in [
                                ("mix", "Grano Bicolor (Simultáneo 1 + 2)"),
                                ("bands", "Grano (Color 1) + Bandas (Color 2)"),
                                ("alternate", "Alternado rápido (Strobe 1 ↔ 2)"),
                                ("pulse", "Pulso suave (Transición 1 ↔ 2)"),
                            ] {
                                if ui.selectable_label(blend == val, label).clicked() {
                                    cfg.blend = Some(val.to_string());
                                    changed = true;
                                }
                            }
                        });
                });
            }

            if !is_start {
                let decay = cfg.decay.clone().unwrap_or_else(|| "smooth".to_string());
                ui.horizontal(|ui| {
                    ui.label("Curva de caída:");
                    egui::ComboBox::from_id_salt(format!("noise_decay_{}", ev.id))
                        .selected_text(match decay.as_str() {
                            "linear" => "Lineal",
                            "exponential" | "exp" => "Exponencial",
                            _ => "Suave (Smooth)",
                        })
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(decay == "smooth", "Suave (Smooth)")
                                .clicked()
                            {
                                cfg.decay = Some("smooth".to_string());
                                changed = true;
                            }
                            if ui.selectable_label(decay == "linear", "Lineal").clicked() {
                                cfg.decay = Some("linear".to_string());
                                changed = true;
                            }
                            if ui
                                .selectable_label(
                                    decay == "exponential" || decay == "exp",
                                    "Exponencial",
                                )
                                .clicked()
                            {
                                cfg.decay = Some("exp".to_string());
                                changed = true;
                            }
                        });
                });
            }

            if changed {
                let prefix = if is_start {
                    "bg.noise.start"
                } else {
                    "bg.noise"
                };
                let new_name = cfg.format_event_with_prefix(prefix);
                let target_tick = if move_to_start_of_level { 0 } else { ev.tick };
                if move_to_start_of_level {
                    let mut cmds = Vec::new();
                    let others_to_remove: Vec<ChartEvent> = state
                        .document
                        .events
                        .iter()
                        .filter(|e| {
                            e.id != ev.id
                                && (e.event_name.starts_with("bg.noise")
                                    || e.event_name.starts_with("cam.noise")
                                    || e.event_name.starts_with("bg.grain")
                                    || e.event_name.starts_with("bg.static"))
                        })
                        .cloned()
                        .collect();
                    if !others_to_remove.is_empty() {
                        cmds.push(Command::DeleteEvents {
                            events: others_to_remove,
                        });
                    }
                    if new_name != ev.event_name || target_tick != ev.tick {
                        cmds.push(Command::ModifyEvent {
                            id: ev.id,
                            old_tick: ev.tick,
                            old_name: ev.event_name.clone(),
                            new_tick: target_tick,
                            new_name,
                        });
                    }
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                    }
                } else if count > 1 {
                    let mut cmds = Vec::new();
                    for e in &state.document.events {
                        let matches = (e.event_name.starts_with("bg.noise")
                            || e.event_name.starts_with("cam.noise")
                            || e.event_name.starts_with("bg.grain")
                            || e.event_name.starts_with("bg.static"))
                            && !e.event_name.contains(".stop");
                        if state.selected_events.contains(&e.id)
                            && matches
                            && e.event_name != new_name
                        {
                            cmds.push(Command::ModifyEvent {
                                id: e.id,
                                old_tick: e.tick,
                                old_name: e.event_name.clone(),
                                new_tick: e.tick,
                                new_name: new_name.clone(),
                            });
                        }
                    }
                    let n = cmds.len();
                    if !cmds.is_empty() {
                        state
                            .history
                            .execute(Command::Batch(cmds), &mut state.document);
                        state.set_status(
                            format!("Configuración aplicada a {n} eventos de Ruido."),
                            COLOR_SUCCESS,
                        );
                    }
                } else if new_name != ev.event_name || target_tick != ev.tick {
                    state.history.execute(
                        Command::ModifyEvent {
                            id: ev.id,
                            old_tick: ev.tick,
                            old_name: ev.event_name.clone(),
                            new_tick: target_tick,
                            new_name,
                        },
                        &mut state.document,
                    );
                }
            }
        }
        EffectCategory::Background(BgEffect::Color { hex }) => {
            ui.label("Vista previa de color:");
            ui.label(format!("Hex: {hex}"));
        }
        EffectCategory::Element(ElEffect::Color { hex }) => {
            ui.label("Color de elementos:");
            ui.label(format!("Hex: {hex}"));
        }
        EffectCategory::Background(BgEffect::BopInterval { interval }) => {
            ui.label(format!("Intervalo de compases: {interval}"));
        }
        _ => {}
    }

    ui.add_space(12.0);
    let del_label = if count > 1 {
        format!("Eliminar {count} Eventos (Supr)")
    } else {
        "Eliminar Efecto (Supr)".to_string()
    };
    if ui.button(del_label).clicked() {
        delete_selected_events(state);
    }
}

fn delete_selected_events(state: &mut AppState) {
    if state.selected_events.is_empty() {
        return;
    }
    let to_remove: Vec<ChartEvent> = state
        .document
        .events
        .iter()
        .filter(|e| state.selected_events.contains(&e.id))
        .cloned()
        .collect();
    let count = to_remove.len();
    if !to_remove.is_empty() {
        let cmd = Command::DeleteEvents { events: to_remove };
        state.history.execute(cmd, &mut state.document);
        state.selected_events.clear();
        state.set_status(format!("{count} efectos eliminados."), COLOR_WARNING);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_batch_modify_multiple_flash_events() {
        let mut state = AppState::new();
        let ev1 = ChartEvent::new(0, "bg.flash");
        let ev2 = ChartEvent::new(192, "bg.flash");
        let ev3 = ChartEvent::new(384, "bg.shake");
        let id1 = ev1.id;
        let id2 = ev2.id;
        let id3 = ev3.id;
        state.document.events = vec![ev1, ev2, ev3];

        // Select all
        state.selected_events.insert(id1);
        state.selected_events.insert(id2);
        state.selected_events.insert(id3);

        // Batch modify flash events with new config
        let new_name =
            "bg.flash(color=#FF0055,color2=#00FFFF,dur=0.6,alpha=0.9,mode=fade,decay=smooth)"
                .to_string();
        let mut cmds = Vec::new();
        for e in &state.document.events {
            if state.selected_events.contains(&e.id) && e.event_name.starts_with("bg.flash") {
                cmds.push(Command::ModifyEvent {
                    id: e.id,
                    old_tick: e.tick,
                    old_name: e.event_name.clone(),
                    new_tick: e.tick,
                    new_name: new_name.clone(),
                });
            }
        }
        assert_eq!(cmds.len(), 2);
        state
            .history
            .execute(Command::Batch(cmds), &mut state.document);

        // Both flash events updated
        assert_eq!(state.document.events[0].event_name, new_name);
        assert_eq!(state.document.events[1].event_name, new_name);
        // Shake event untouched
        assert_eq!(state.document.events[2].event_name, "bg.shake");

        // Undo batch in a single step
        state.history.undo(&mut state.document);
        assert_eq!(state.document.events[0].event_name, "bg.flash");
        assert_eq!(state.document.events[1].event_name, "bg.flash");
    }

    #[test]
    fn test_batch_delete_selected_events() {
        let mut state = AppState::new();
        let ev1 = ChartEvent::new(0, "bg.flash");
        let ev2 = ChartEvent::new(192, "bg.flash");
        let ev3 = ChartEvent::new(384, "bg.shake");
        let id1 = ev1.id;
        let id2 = ev2.id;
        state.document.events = vec![ev1, ev2, ev3];

        state.selected_events.insert(id1);
        state.selected_events.insert(id2);

        delete_selected_events(&mut state);
        assert_eq!(state.document.events.len(), 1);
        assert_eq!(state.document.events[0].event_name, "bg.shake");
        assert!(state.selected_events.is_empty());

        state.history.undo(&mut state.document);
        assert_eq!(state.document.events.len(), 3);
    }
}
