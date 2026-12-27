use crate::app_state::{AppState, EffectTrackKind};
use crate::compact::{compact_pane, is_compact, is_low, pane};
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

/// A phone on its side only has room for one of the panes.
fn render_low_effects(ui: &mut Ui, state: &mut AppState) {
    match pane(ui, "effects_low", &["Línea", "Monitor", "Efectos", "Ajustes"]) {
        0 => effects_workspace::timeline(ui, state),
        1 => render_effects_notes_monitor(ui, state),
        2 => effects_workspace::catalog(ui, state),
        _ => effects_workspace::inspector(ui, state),
    }
    effects_tools::show_window(ui.ctx(), state);
}

pub fn render_tab_effects(ui: &mut Ui, state: &mut AppState) {
    if is_low(ui.ctx()) {
        render_low_effects(ui, state);
        return;
    }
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

    if is_compact(ui.ctx()) {
        let mut top = compact_pane(ui, "effects_top_pane", top_rect);
        match pane(&mut top, "effects", &["Monitor", "Efectos", "Ajustes"]) {
            0 => render_effects_notes_monitor(&mut top, state),
            1 => effects_workspace::catalog(&mut top, state),
            _ => effects_workspace::inspector(&mut top, state),
        }
        let mut timeline = compact_pane(ui, "effects_capcut_timeline_pane", timeline_rect);
        effects_workspace::timeline(&mut timeline, state);
        effects_tools::show_window(ui.ctx(), state);
        return;
    }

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

pub(super) fn render_effects_notes_monitor(ui: &mut Ui, state: &mut AppState) {
    let avail = ui.available_size();
    if avail.x <= 10.0 || avail.y <= 10.0 {
        return;
    }

    // Top Header bar of the monitor
    let header_height = 24.0;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Monitor")
                .strong()
                .color(COLOR_TEXT_PRIMARY),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !crate::studio::WEB {
                super::tab_preview::preview_fps_selector(ui, state);
            }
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
        format!("🔖 {}", name.get("section ".len()..).unwrap_or(""))
    } else if name.chars().count() > 10 {
        format!("{}…", name.chars().take(9).collect::<String>())
    } else {
        name.to_string()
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
