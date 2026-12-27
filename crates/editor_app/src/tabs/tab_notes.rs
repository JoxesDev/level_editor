use crate::compact::{is_compact, pane};
use crate::app_state::AppState;
use crate::render_helpers::*;
use crate::theme::*;
use editor_preview::evaluator::evaluate_game_state;
use egui::{vec2, Color32, Pos2, Rect, Stroke, Ui};

#[path = "horizontal_notes.rs"]
mod horizontal_notes;
#[path = "note_editing.rs"]
mod note_editing;
pub use horizontal_notes::render_horizontal_notes;
pub use note_editing::grid_marks;
pub use note_editing::handle_note_shortcuts;
use note_editing::*;

pub const WAVEFORM_VISIBILITY_ID: &str = "notes_editing_waveform";

pub fn set_horizontal_layout(ctx: &egui::Context, horizontal: bool) {
    let mut tools = load_tools(ctx);
    tools.horizontal = horizontal;
    save_tools(ctx, tools);
}

#[derive(Clone)]
pub struct HighwayCanvasResult {
    #[allow(dead_code)]
    pub highway_rect: Rect,
    pub highway_left: f32,
    pub highway_right: f32,
    pub lane_width: f32,
    pub receptor_y: f32,
    pub hits: Vec<(Rect, NoteHit)>,
    pub event_hits: Vec<(Rect, editor_core::document::ChartEvent)>,
}

pub fn draw_notes_highway(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    state: &AppState,
    show_waveform: bool,
    hover_pos: Option<Pos2>,
    read_only: bool,
) -> HighwayCanvasResult {
    let cur_time = state.audio.playhead_seconds;
    let game_state = evaluate_game_state(
        &state.document,
        &state.timing,
        cur_time,
        state.preview_note_speed,
    );

    // In read_only (Effects Monitor) mode, use exact 1:1 Unity world-unit scale
    // (camera base ortho height = 4.0 world units, lane spacing = 0.39615298 world units,
    // note speed = preview_note_speed world units/sec) and apply camera zoom / bop / shake.
    let base_ppu = (rect.height() / UNITY_CAMERA_HEIGHT_WORLD).max(1.0);
    let ppu = if read_only {
        base_ppu * game_state.camera_zoom
    } else {
        base_ppu
    };

    let (lane_width, pps, shake_x, receptor_y) = if read_only {
        let lw = UNITY_LANE_SPACING_WORLD * ppu;
        let note_pps = (state.preview_note_speed.clamp(1.0, 7.0) * ppu).max(1.0);
        let sx = -game_state.shake_offset.0 * ppu;
        let sy = game_state.shake_offset.1 * ppu;
        let rec_y = rect.center().y - UNITY_RECEPTOR_WORLD_Y * ppu + sy;
        (lw, note_pps, sx, rec_y)
    } else {
        let lw = (rect.width() / 7.4).clamp(24.0, 66.0);
        let rec_y = rect.top() + rect.height() * UNITY_RECEPTOR_SCREEN_Y;
        (lw, state.pixels_per_second, 0.0, rec_y)
    };
    let highway_width = lane_width * 5.0;

    let highway_left = rect.center().x - highway_width * 0.5 + shake_x;
    let highway_right = highway_left + highway_width;
    let highway_rect = Rect::from_min_max(
        Pos2::new(highway_left, rect.top()),
        Pos2::new(highway_right, rect.bottom()),
    );

    let note_width = lane_width * UNITY_NOTE_WIDTH_PER_LANE;
    let note_height = note_width * UNITY_NOTE_ASPECT;
    let receptor_height = note_width * UNITY_RECEPTOR_ASPECT;

    let to_color = |rgba: [f32; 4]| {
        Color32::from_rgba_unmultiplied(
            (rgba[0] * 255.0) as u8,
            (rgba[1] * 255.0) as u8,
            (rgba[2] * 255.0) as u8,
            (rgba[3] * 255.0) as u8,
        )
    };
    let theme_color = to_color(game_state.bg_color);
    let elements_color = to_color(game_state.el_color);
    let distorted_geometry = |index: usize, center: Pos2, width: f32, height: f32| {
        let amount = if read_only {
            game_state.element_distortion[index]
        } else {
            0.0
        };
        let phase = cur_time * game_state.distortion_speed * std::f32::consts::TAU;
        let wave = ((center.y - rect.top()) / rect.height().max(1.0)
            * game_state.distortion_frequency
            + phase)
            .sin()
            * amount;
        let wave_y = ((center.x - rect.left()) / rect.width().max(1.0)
            * game_state.distortion_frequency
            * 0.7
            + phase * 0.8)
            .cos()
            * amount;
        (
            center + vec2(wave * width * 0.08, wave_y * height * 0.04),
            width * (1.0 + wave * 0.2),
            height * (1.0 + wave_y * 0.12),
        )
    };
    painter.rect_filled(rect, 0.0, theme_color);

    // Level Background Artwork (rendered behind lanes, reactive to zoom/bop/shake/color effects)
    if let Some(bg_tex) = crate::background::get_or_load_background_texture(ctx, &state.document, cur_time) {
        let size = bg_tex.size_vec2();
        if size.x > 0.0 && size.y > 0.0 {
            let img_aspect = size.x / size.y;
            let rect_aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
            let (vis_w, vis_h) = if rect_aspect > img_aspect {
                (1.0, (img_aspect / rect_aspect).clamp(0.01, 1.0))
            } else {
                ((rect_aspect / img_aspect).clamp(0.01, 1.0), 1.0)
            };
            let shake_mag = game_state.shake_offset.0.abs() + game_state.shake_offset.1.abs();
            let zoom = (game_state.camera_zoom.max(0.5) * (1.0 + shake_mag * 0.28)).max(0.5);
            let z_vis_w = (vis_w / zoom).clamp(0.01, 1.0);
            let z_vis_h = (vis_h / zoom).clamp(0.01, 1.0);
            let shift_u =
                (game_state.shake_offset.0 / (UNITY_CAMERA_HEIGHT_WORLD * rect_aspect)) * z_vis_w;
            let shift_v = (-game_state.shake_offset.1 / UNITY_CAMERA_HEIGHT_WORLD) * z_vis_h;
            let max_u0 = (1.0 - z_vis_w).max(0.0);
            let max_v0 = (1.0 - z_vis_h).max(0.0);
            let u0 = ((1.0 - z_vis_w) * 0.5 + shift_u).clamp(0.0, max_u0);
            let v0 = ((1.0 - z_vis_h) * 0.5 + shift_v).clamp(0.0, max_v0);
            let uv = Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u0 + z_vis_w, v0 + z_vis_h));
            let bg_tint = if game_state.has_bg_color_override {
                let r =
                    ((0.25 + 0.75 * game_state.bg_color[0].clamp(0.0, 1.0)) * 255.0).round() as u8;
                let g =
                    ((0.25 + 0.75 * game_state.bg_color[1].clamp(0.0, 1.0)) * 255.0).round() as u8;
                let b =
                    ((0.25 + 0.75 * game_state.bg_color[2].clamp(0.0, 1.0)) * 255.0).round() as u8;
                Color32::from_rgb(r, g, b)
            } else {
                Color32::WHITE
            };
            if game_state.background_distortion > 0.0 {
                let mut mesh = egui::Mesh::with_texture(bg_tex.id());
                let phase = cur_time * game_state.distortion_speed * std::f32::consts::TAU;
                for y in 0..=24 {
                    for x in 0..=24 {
                        let u = x as f32 / 24.0;
                        let v = y as f32 / 24.0;
                        let warped_u = (u
                            + (v * game_state.distortion_frequency + phase).sin()
                                * game_state.background_distortion
                                * 0.07)
                            .clamp(0.0, 1.0);
                        let warped_v = (v
                            + (u * game_state.distortion_frequency * 0.7 + phase * 0.8).cos()
                                * game_state.background_distortion
                                * 0.035)
                            .clamp(0.0, 1.0);
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: Pos2::new(
                                rect.left() + u * rect.width(),
                                rect.top() + v * rect.height(),
                            ),
                            uv: Pos2::new(
                                uv.left() + warped_u * uv.width(),
                                uv.top() + warped_v * uv.height(),
                            ),
                            color: bg_tint,
                        });
                        if x < 24 && y < 24 {
                            let i = (y * 25 + x) as u32;
                            mesh.add_triangle(i, i + 1, i + 25);
                            mesh.add_triangle(i + 1, i + 26, i + 25);
                        }
                    }
                }
                painter.add(egui::Shape::mesh(mesh));
            } else {
                painter.image(bg_tex.id(), rect, uv, bg_tint);
            }
        }
    }

    if read_only
        || game_state.is_particles_active
        || game_state.is_rain_active
        || !game_state.burst_events.is_empty()
    {
        draw_unity_background_particles_and_rain(
            painter,
            rect,
            ppu,
            cur_time,
            elements_color,
            game_state.is_particles_active,
            game_state.is_rain_active,
            &game_state.burst_events,
        );
    }
    if !read_only && game_state.flash_alpha > 0.005 {
        // In interactive note editing mode, keep flash soft and behind notes for legibility
        draw_unity_flash(
            painter,
            rect,
            game_state.flash_alpha.clamp(0.0, 1.0) * (220.0 / 255.0),
            game_state.flash_color,
            game_state.flash_color2,
            game_state.flash_color3,
            game_state.flash_has_color2,
            game_state.flash_has_color3,
            &game_state.flash_mode,
        );
    }

    // LaneBackingController: padding .65 world units on either side,
    // dark (.02, .02, .04) cover with default opacity .45.
    let backing_width = lane_width * (4.0 + 1.3 / (0.6285 * 0.630315));
    let backing_rect = Rect::from_center_size(
        Pos2::new(rect.center().x + shake_x, rect.center().y),
        vec2(backing_width, rect.height()),
    );
    painter.rect_filled(
        backing_rect,
        0.0,
        Color32::from_rgba_unmultiplied(5, 5, 10, (115.0 * game_state.element_opacity[2]) as u8),
    );

    if show_waveform {
        draw_highway_waveform(
            painter,
            highway_rect,
            cur_time,
            pps,
            receptor_y,
            state.waveform.as_ref(),
        );
    }

    // Unity's lane lines run through receptor centers, ending at their top.
    for i in 0..5 {
        let lx = highway_left + (i as f32 + 0.5) * lane_width;
        painter.line_segment(
            [
                Pos2::new(lx, rect.top()),
                Pos2::new(lx, receptor_y - receptor_height * 0.5),
            ],
            Stroke::new(
                1.0_f32,
                elements_color.linear_multiply(0.35 * game_state.element_opacity[2]),
            ),
        );
    }

    // Beat and Measure Grid Lines
    let res = state.document.resolution.max(1);
    let (start_sec, end_sec) = visible_note_times(cur_time, rect, receptor_y, pps);

    let start_tick = state.timing.seconds_to_tick(start_sec);
    let end_tick = state.timing.seconds_to_tick(end_sec);

    let step_ticks = state.snap.ticks_per_step(res).max(1);
    let min_ticks =
        ((end_tick - start_tick).max(1) as f32 / rect.height().max(1.0) * 3.0).ceil() as i64;
    let draw_step = step_ticks * ((min_ticks + step_ticks - 1) / step_ticks).max(1);
    for (t, position) in grid_marks(state, start_tick, end_tick, draw_step) {
        let t_sec = state.timing.tick_to_seconds(t);
        let y = receptor_y - (t_sec - cur_time) * pps;

        if y >= rect.top() && y <= rect.bottom() {
            let is_measure = t == position.measure_start;
            let is_beat = position.tick_in_beat == 0;

            if is_measure {
                painter.line_segment(
                    [Pos2::new(highway_left, y), Pos2::new(highway_right, y)],
                    Stroke::new(1.8_f32, Color32::from_rgb(0x01, 0xD9, 0xFA)),
                );

                let measure_num = position.measure;
                let current_bpm = state.timing.bpm_at_tick(t);
                let badge_rect = draw_measure_badge(
                    painter,
                    Pos2::new(highway_left - 10.0, y),
                    measure_num,
                    current_bpm,
                    t_sec,
                );

                painter.line_segment(
                    [Pos2::new(badge_rect.right(), y), Pos2::new(highway_left, y)],
                    Stroke::new(1.0_f32, Color32::from_rgba_premultiplied(1, 217, 250, 160)),
                );
            } else if is_beat {
                painter.line_segment(
                    [Pos2::new(highway_left, y), Pos2::new(highway_right, y)],
                    Stroke::new(1.0_f32, Color32::from_rgb(0x35, 0x48, 0x60)),
                );
            } else {
                painter.line_segment(
                    [Pos2::new(highway_left, y), Pos2::new(highway_right, y)],
                    Stroke::new(0.8_f32, Color32::from_rgb(0x22, 0x2C, 0x3C)),
                );
            }
        }
    }

    // Playhead baseline
    painter.line_segment(
        [
            Pos2::new(highway_left, receptor_y),
            Pos2::new(highway_right, receptor_y),
        ],
        Stroke::new(1.0_f32, COLOR_ACCENT_TEAL.linear_multiply(0.5)),
    );

    // Original Unity receptor sprites and letter prompts
    for i in 0..5 {
        let lane_x = highway_left + (i as f32) * lane_width;
        let center_x = lane_x + lane_width * 0.5;
        let col = elements_color;

        let is_pressed = state.practice_lane_press[i]
            || (state.preview_autoplay && is_lane_active_now(state, i, cur_time));

        let (el_center, el_scale, el_rot, el_flash) = if read_only {
            (
                Pos2::new(
                    center_x + game_state.el_shake_offset.0 * ppu,
                    receptor_y - game_state.el_shake_offset.1 * ppu,
                ),
                game_state.el_scale,
                game_state.el_rotation_deg,
                game_state.el_flash,
            )
        } else {
            (Pos2::new(center_x, receptor_y), 1.0, 0.0, 0.0)
        };

        let (el_center, el_width, el_height) =
            distorted_geometry(1, el_center, note_width, receptor_height);
        draw_hollow_receptor_with_effects(
            painter,
            el_center,
            el_width,
            el_height,
            is_pressed,
            col,
            el_scale,
            el_rot,
            el_flash,
            game_state.element_opacity[1],
        );

        draw_unity_key_label_opacity(
            painter,
            Pos2::new(
                center_x,
                receptor_y + receptor_height * 0.5 + note_width * (0.08 / 0.3711315),
            ),
            ["A", "S", "J", "K", "L"][i],
            is_pressed,
            game_state.element_opacity[3],
        );
    }

    let notes = if read_only {
        state
            .document
            .active_track()
            .map(|track| track.notes.clone())
            .unwrap_or_default()
    } else {
        displayed_notes(ctx, state)
    };
    let mut hits = Vec::new();
    for note in &notes {
        let lane = match note.lane {
            0..=4 => note.lane as usize,
            7 => 0,
            _ => continue,
        };
        let note_sec = state.timing.tick_to_seconds(note.tick);
        let note_y = receptor_y - (note_sec - cur_time) * pps;
        let center_x = highway_left + (lane as f32 + 0.5) * lane_width;
        let selected = !read_only && state.selected_notes.contains(&note.id);
        if note.is_hold() {
            let end_sec = note_sec
                + state
                    .timing
                    .hold_duration_unity_compat(note.tick, note.length);
            let end_y = receptor_y - (end_sec - cur_time) * pps;
            draw_hold_ribbon(
                painter,
                end_y,
                note_y - note_height * 0.44,
                center_x,
                note_width * UNITY_TAIL_WIDTH_PER_NOTE,
                selected,
                elements_color.linear_multiply(game_state.element_opacity[0]),
            );
            let handle =
                Rect::from_center_size(Pos2::new(center_x, end_y), vec2(note_width * 0.45, 12.0));
            painter.line_segment(
                [handle.left_center(), handle.right_center()],
                Stroke::new(
                    2.0_f32,
                    elements_color.linear_multiply(game_state.element_opacity[0]),
                ),
            );
            let tail = Rect::from_min_max(
                Pos2::new(center_x - 8.0, end_y.min(note_y)),
                Pos2::new(center_x + 8.0, end_y.max(note_y)),
            );
            hits.push((
                handle.union(tail),
                NoteHit {
                    id: note.id,
                    tail: true,
                },
            ));
        }
        let (head_center, head_width, head_height) =
            distorted_geometry(0, Pos2::new(center_x, note_y), note_width, note_height);
        let head = Rect::from_center_size(head_center, vec2(head_width, head_height));
        let hovered = !read_only && hover_pos.is_some_and(|p| head.contains(p));
        if head.intersects(rect) {
            draw_diamond_note(
                painter,
                head_center,
                head_width,
                head_height,
                selected,
                hovered,
                elements_color.linear_multiply(game_state.element_opacity[0]),
            );
        }
        hits.push((
            head,
            NoteHit {
                id: note.id,
                tail: false,
            },
        ));
    }

    let mut event_hits = Vec::new();
    let mut event_rows = std::collections::HashMap::<i64, f32>::new();
    for event in &state.document.events {
        let y = receptor_y - (state.timing.tick_to_seconds(event.tick) - cur_time) * pps;
        if y < rect.top() - 15.0 || y > rect.bottom() + 15.0 {
            continue;
        }
        let offset = event_rows.entry(event.tick).or_default();
        let x = highway_right + 10.0 + *offset;
        let color = if event.event_name.starts_with("section ") {
            Color32::from_rgb(135, 150, 245)
        } else {
            Color32::from_rgb(211, 132, 239)
        };
        let label = editor_core::keyframes::KeyframeClip::parse(&event.event_name)
            .map(|clip| {
                if clip.keys.len() > 1 {
                    format!("Animación: {}", clip.target.label())
                } else {
                    clip.target.label().to_owned()
                }
            })
            .unwrap_or_else(|| event.event_name.clone());
        let font = egui::FontId::proportional(11.0);
        let mut galley = painter.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE);
        // Phones leave little room beside the track: drop the prefix, then shorten.
        let room = rect.right() - x - 16.0;
        if galley.size().x > room {
            let short = label.strip_prefix("section ").unwrap_or(&label).to_owned();
            let mut job = egui::text::LayoutJob::simple_singleline(short, font, Color32::WHITE);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(24.0));
            galley = painter.layout_job(job);
        }
        let badge = Rect::from_min_size(Pos2::new(x, y - 10.0), vec2(galley.size().x + 12.0, 20.0));
        painter.rect_filled(badge, 3.0, Color32::from_rgb(23, 27, 40));
        painter.rect_stroke(
            badge,
            3.0,
            Stroke::new(
                if state.selected_events.contains(&event.id) {
                    2.0
                } else {
                    1.0_f32
                },
                color,
            ),
        );
        painter.galley(badge.min + vec2(6.0, 3.0), galley, Color32::WHITE);
        *offset += badge.width() + 5.0;
        event_hits.push((badge, event.clone()));
    }

    for line in &state.document.lyrics.main {
        let y = receptor_y - (line.time - cur_time) * pps;
        if y < rect.top() - 15.0 || y > rect.bottom() + 15.0 {
            continue;
        }
        let galley = painter.layout_no_wrap(
            line.text.clone(),
            egui::FontId::proportional(11.0),
            Color32::WHITE,
        );
        let x = (highway_left - galley.size().x - 14.0).max(rect.left() + 4.0);
        let badge = Rect::from_min_size(Pos2::new(x, y - 10.0), vec2(galley.size().x + 10.0, 20.0));
        painter.rect_filled(badge, 3.0, Color32::from_rgb(17, 49, 46));
        painter.galley(badge.min + vec2(5.0, 3.0), galley, Color32::WHITE);
    }

    // Render screen-space Noise and Vignette overlays (BG_FlashCanvas sortingOrder = 32760)
    draw_unity_noise(
        painter,
        rect,
        cur_time,
        game_state.noise_alpha,
        game_state.noise_color,
        game_state.noise_color2,
        game_state.noise_has_color2,
        &game_state.noise_blend,
        &game_state.noise_mode,
        game_state.noise_density,
        game_state.noise_scale,
        game_state.noise_speed,
        game_state.noise_bands,
    );
    draw_unity_vignette(
        painter,
        rect,
        game_state.vignette_alpha,
        game_state.vignette_color,
        game_state.vignette_smoothness,
    );

    // In 1:1 Monitor mode (`read_only`), paint BG_FlashCanvas (sortingOrder = 32760)
    // on top of the highway, notes, and UI elements with exact 1:1 C# alpha.
    if read_only && game_state.flash_alpha > 0.005 {
        draw_unity_flash(
            painter,
            rect,
            game_state.flash_alpha,
            game_state.flash_color,
            game_state.flash_color2,
            game_state.flash_color3,
            game_state.flash_has_color2,
            game_state.flash_has_color3,
            &game_state.flash_mode,
        );
    }

    if read_only && game_state.blackout > 0.0 {
        painter.rect_filled(
            rect,
            0.0,
            Color32::from_black_alpha((game_state.blackout * 255.0).round() as u8),
        );
    }
    HighwayCanvasResult {
        highway_rect,
        highway_left,
        highway_right,
        lane_width,
        receptor_y,
        hits,
        event_hits,
    }
}

pub fn render_tab_notes(ui: &mut Ui, state: &mut AppState) {
    let horizontal = render_note_toolbar(ui, state);
    handle_note_shortcuts(ui.ctx(), state);
    if horizontal {
        render_horizontal_notes(ui, state);
        return;
    }

    let show_waveform = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(egui::Id::new(WAVEFORM_VISIBILITY_ID)).unwrap_or(true));

    let compact = is_compact(ui.ctx());
    if compact && pane(ui, "notes", &["Pista", "Herramientas"]) == 1 {
        egui::ScrollArea::vertical()
            .id_salt("notes_inspector_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| render_notes_inspector(ui, state));
        return;
    }

    // 2. Main Highway Canvas on Left/Center, Inspector on Right
    ui.horizontal_top(|ui| {
        let workspace_height = ui.available_height().max(1.0);
        let inspector_width = if compact { 0.0 } else { 280.0 };
        let canvas_size = vec2((ui.available_width() - inspector_width).max(1.0), workspace_height);
        let (response, painter) = ui.allocate_painter(canvas_size, egui::Sense::click_and_drag());
        let rect = response.rect;

        let cur_time = state.audio.playhead_seconds;
        let pps = state.pixels_per_second;

        let res = draw_notes_highway(
            ui.ctx(),
            &painter,
            rect,
            state,
            show_waveform,
            response.hover_pos(),
            false,
        );

        let event_at = |pos: Pos2| {
            res.event_hits
                .iter()
                .rev()
                .find(|(badge, _)| badge.contains(pos))
                .map(|(_, event)| event)
        };
        let note_at = |pos: Pos2| {
            res.hits
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(pos))
                .map(|(_, hit)| *hit)
        };
        let event = response.interact_pointer_pos().and_then(event_at);
        let blocked = canvas_pointer_blocked(&response);
        if let Some(event) = event.filter(|_| response.clicked() && !blocked) {
            state.selected_events.clear();
            state.selected_events.insert(event.id);
        }

        let timing = editor_timing::TimingEngine::new(
            state.document.resolution,
            state.document.offset,
            &state.document.bpm_changes,
        );
        let snap = state.snap;
        let resolution = state.document.resolution;

        let in_lanes = |pos: Pos2| pos.x >= res.highway_left && pos.x <= res.highway_right;
        let navigation = touch_navigation(ui, state, &response, in_lanes);
        if let Some(movement) = navigation.filter(|movement| movement.y != 0.0) {
            state.audio.seek((cur_time + movement.y / pps).max(0.0));
        }

        if !blocked && navigation.is_none() {
            interact_notes(
                ui,
                state,
                &response,
                note_at,
                |pos, hold_start| {
                    let seconds = cur_time + (res.receptor_y - pos.y) / pps;
                    let tick = if let Some(start) = hold_start {
                        // Unity keeps the starting BPM for the full hold, including across tempo changes.
                        let elapsed = seconds - timing.tick_to_seconds(start);
                        let ticks =
                            (f64::from(elapsed) / timing.seconds_per_tick_at(start)).round() as i64;
                        start.saturating_add(ticks)
                    } else {
                        timing.seconds_to_tick(seconds)
                    };
                    let tick = snap.snap(tick, resolution);
                    let lane = (((pos.x - res.highway_left) / res.lane_width).floor() as i32)
                        .clamp(0, 4) as u32;
                    (tick, lane)
                },
                |pos| {
                    rect.contains(pos)
                        && pos.x >= res.highway_left
                        && pos.x <= res.highway_right
                        && event_at(pos).is_none()
                },
                |note| {
                    Pos2::new(
                        res.highway_left
                            + (editor_core::note_tools::playable_lane(note.lane) as f32 + 0.5)
                                * res.lane_width,
                        res.receptor_y - (timing.tick_to_seconds(note.tick) - cur_time) * pps,
                    )
                },
            );
        }

        let menu_id = response.id.with("note_menu_target");
        let document_id = state.document.id;
        let track_id = state.document.active_track().map(|track| track.id);
        if response.secondary_clicked() && response.hovered() {
            if event.is_none() {
                focus_context_note(state, response.interact_pointer_pos().and_then(note_at));
            }
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    menu_id,
                    (document_id, track_id, event.map(|event| event.id)),
                );
            });
        }
        response.context_menu(|ui| {
            let Some((menu_doc, menu_track, event_id)) = ui.ctx().data(|data| {
                data.get_temp::<(uuid::Uuid, Option<uuid::Uuid>, Option<uuid::Uuid>)>(menu_id)
            }) else {
                ui.close_menu();
                return;
            };
            if menu_doc != document_id || menu_track != track_id {
                ui.close_menu();
            } else if let Some(event_id) = event_id {
                if let Some(event) = state
                    .document
                    .events
                    .iter()
                    .find(|event| event.id == event_id)
                {
                    ui.label(&event.event_name);
                    if ui.button("Eliminar evento").clicked() {
                        state.history.execute(
                            editor_core::commands::Command::DeleteEvents {
                                events: vec![event.clone()],
                            },
                            &mut state.document,
                        );
                        state.selected_events.remove(&event_id);
                        ui.close_menu();
                    }
                } else {
                    ui.close_menu();
                }
            } else {
                render_canvas_note_actions(ui, state);
            }
        });

        if compact {
            return;
        }
        // 3. Right Inspector Panel
        ui.separator();
        ui.vertical(|ui| {
            ui.set_width(260.0);
            egui::ScrollArea::vertical()
                .id_salt("notes_inspector_scroll")
                .max_height(workspace_height)
                .auto_shrink([false, false])
                .show(ui, |ui| render_notes_inspector(ui, state));
        });
    });
}

pub fn is_lane_active_now(state: &AppState, lane: usize, cur_time: f32) -> bool {
    if let Some(track) = state.document.active_track() {
        for n in &track.notes {
            if n.lane as usize == lane || (n.lane == 7 && lane == 0) {
                let note_time = state.timing.tick_to_seconds(n.tick);
                let duration = state.timing.hold_duration_unity_compat(n.tick, n.length);
                if (cur_time - note_time).abs() < 0.07
                    || (n.is_hold() && cur_time >= note_time && cur_time <= note_time + duration)
                {
                    return true;
                }
            }
        }
    }
    false
}
