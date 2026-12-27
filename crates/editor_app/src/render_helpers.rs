use editor_audio::decoder::WaveformData;
use egui::{vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke};

// Geometry from Game.unity and note.prefab. The editing canvas may zoom time
// independently, but sprites keep the proportions used by the game.
pub const UNITY_CAMERA_HEIGHT_WORLD: f32 = 4.0;
pub const UNITY_LANE_SPACING_WORLD: f32 = 0.6285 * 0.630315;
pub const UNITY_RECEPTOR_WORLD_Y: f32 = -1.668 + 0.423 * 0.6771625;
pub const UNITY_NOTE_ASPECT: f32 = 0.13 / 0.23;
pub const UNITY_RECEPTOR_ASPECT: f32 = (0.13 * 0.6771625) / (0.23 * 0.630315);
pub const UNITY_NOTE_WIDTH_PER_LANE: f32 = (2.56 * 0.23) / 0.6285;
pub const UNITY_TAIL_WIDTH_PER_NOTE: f32 = 0.08 / 0.3711315;
pub const UNITY_RECEPTOR_SCREEN_Y: f32 = (2.0 - UNITY_RECEPTOR_WORLD_Y) / UNITY_CAMERA_HEIGHT_WORLD;

/// Time limits for a downward scrolling editing canvas, including time below
/// the playhead. Keeping this inverse of y = receptor_y - (t - now) * pps
/// makes the beat grid cover the same region as notes and pointer placement.
pub fn visible_note_times(now: f32, rect: Rect, receptor_y: f32, pps: f32) -> (f32, f32) {
    let pps = pps.max(1.0);
    (
        now - (rect.bottom() - receptor_y) / pps,
        now + (receptor_y - rect.top()) / pps,
    )
}

fn unity_diamond_texture(
    painter: &Painter,
    name: &'static str,
    alpha: &'static [u8],
) -> egui::TextureHandle {
    let id = egui::Id::new(("unity-diamond-mask", name));
    if let Some(texture) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return texture;
    }
    let pixels = alpha
        .iter()
        .map(|&a| Color32::from_white_alpha(a))
        .collect();
    let texture = painter.ctx().load_texture(
        name,
        egui::ColorImage {
            size: [256, 256],
            pixels,
        },
        egui::TextureOptions::LINEAR,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

fn paint_unity_diamond(
    painter: &Painter,
    center: Pos2,
    width: f32,
    height: f32,
    color: Color32,
    name: &'static str,
    alpha: &'static [u8],
) {
    paint_unity_diamond_rotated(painter, center, width, height, 0.0, color, name, alpha);
}

#[allow(clippy::too_many_arguments)]
fn paint_unity_diamond_rotated(
    painter: &Painter,
    center: Pos2,
    width: f32,
    height: f32,
    rotation_rad: f32,
    color: Color32,
    name: &'static str,
    alpha: &'static [u8],
) {
    let texture = unity_diamond_texture(painter, name, alpha);
    if rotation_rad.abs() < 0.001 {
        painter.image(
            texture.id(),
            Rect::from_center_size(center, vec2(width, height)),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
        return;
    }
    let hw = width * 0.5;
    let hh = height * 0.5;
    let (sin_r, cos_r) = rotation_rad.sin_cos();
    let rot = |dx: f32, dy: f32| -> Pos2 {
        Pos2::new(
            center.x + dx * cos_r - dy * sin_r,
            center.y + dx * sin_r + dy * cos_r,
        )
    };
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for (pos, uv) in [
        (rot(-hw, -hh), Pos2::new(0.0, 0.0)),
        (rot(hw, -hh), Pos2::new(1.0, 0.0)),
        (rot(hw, hh), Pos2::new(1.0, 1.0)),
        (rot(-hw, hh), Pos2::new(0.0, 1.0)),
    ] {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Draws the vertical audio waveform along the center of the highway track
pub fn draw_highway_waveform(
    painter: &Painter,
    highway_rect: Rect,
    playhead_sec: f32,
    pps: f32,
    receptor_y: f32,
    waveform: Option<&WaveformData>,
) {
    let wf = match waveform {
        Some(w) if !w.peaks_100hz.is_empty() => w,
        _ => return,
    };

    let center_x = highway_rect.center().x;
    let max_half_width = (highway_rect.width() * 0.42).clamp(40.0, 140.0);

    let y_start = highway_rect.top().max(0.0);
    let y_end = highway_rect.bottom();

    // Step by 2 pixels vertically for smooth curve without heavy draw calls
    let mut y = y_start;
    while y <= y_end {
        let t_sec = playhead_sec + (receptor_y - y) / pps;
        if t_sec >= 0.0 && t_sec <= wf.duration_seconds {
            // Sample amplitude from detailed peaks (1000Hz or 100Hz)
            let amp = sample_waveform_amplitude(wf, t_sec);
            if amp > 0.015 {
                let dx = (amp * max_half_width).clamp(1.5, max_half_width);

                // Outer cyan glow bar
                painter.line_segment(
                    [Pos2::new(center_x - dx, y), Pos2::new(center_x + dx, y)],
                    Stroke::new(2.0_f32, Color32::from_rgba_premultiplied(0, 229, 255, 65)),
                );

                // Inner bright transient core
                let inner_dx = dx * 0.45;
                painter.line_segment(
                    [
                        Pos2::new(center_x - inner_dx, y),
                        Pos2::new(center_x + inner_dx, y),
                    ],
                    Stroke::new(
                        2.0_f32,
                        Color32::from_rgba_premultiplied(180, 248, 255, 140),
                    ),
                );
            }
        }
        y += 2.0;
    }
}

fn sample_waveform_amplitude(wf: &WaveformData, t_sec: f32) -> f32 {
    wf.peak_at(t_sec, true)
        .map_or(0.0, |peak| (peak.max - peak.min).clamp(0.0, 1.0))
}

/// Paints the original Unity SolidDiamond sprite with the song's element tint.
/// Selection and hover outlines are editing overlays, separate from the sprite.
pub fn draw_diamond_note(
    painter: &Painter,
    center: Pos2,
    width: f32,
    height: f32,
    is_selected: bool,
    is_hovered: bool,
    elements_color: Color32,
) {
    paint_unity_diamond(
        painter,
        center,
        width,
        height,
        elements_color,
        "Unity/SolidDiamond",
        include_bytes!("../assets/unity/SolidDiamond.alpha"),
    );
    if is_selected || is_hovered {
        let hw = width * 0.5 + 2.0;
        let hh = height * 0.5 + 2.0;
        painter.add(egui::Shape::closed_line(
            vec![
                Pos2::new(center.x, center.y - hh),
                Pos2::new(center.x + hw, center.y),
                Pos2::new(center.x, center.y + hh),
                Pos2::new(center.x - hw, center.y),
            ],
            Stroke::new(
                if is_selected { 2.0 } else { 1.0_f32 },
                if is_selected {
                    Color32::from_rgb(0, 229, 255)
                } else {
                    Color32::WHITE
                },
            ),
        ));
    }
}

/// Original HollowDiamond / SemiFilledDiamond receptor states from Game.unity.
pub fn draw_hollow_receptor(
    painter: &Painter,
    center: Pos2,
    width: f32,
    height: f32,
    is_pressed: bool,
    elements_color: Color32,
) {
    draw_hollow_receptor_with_effects(
        painter,
        center,
        width,
        height,
        is_pressed,
        elements_color,
        1.0,
        0.0,
        0.0,
        1.0,
    );
}

/// Receptor rendering with 1:1 Unity `ElementEffectReceiver` transforms (`el.pulse`, `el.spin`, `el.flash`).
#[allow(clippy::too_many_arguments)]
pub fn draw_hollow_receptor_with_effects(
    painter: &Painter,
    center: Pos2,
    width: f32,
    height: f32,
    is_pressed: bool,
    elements_color: Color32,
    el_scale: f32,
    el_rotation_deg: f32,
    el_flash: f32,
    opacity: f32,
) {
    let (name, alpha, base_tint): (&'static str, &'static [u8], Color32) = if is_pressed {
        let brighten = |component: u8| (component as f32 * 0.20 + 255.0 * 0.80) as u8;
        (
            "Unity/SemiFilledDiamond",
            include_bytes!("../assets/unity/SemiFilledDiamond.alpha"),
            Color32::from_rgb(
                brighten(elements_color.r()),
                brighten(elements_color.g()),
                brighten(elements_color.b()),
            ),
        )
    } else {
        (
            "Unity/HollowDiamond",
            include_bytes!("../assets/unity/HollowDiamond.alpha"),
            Color32::from_rgba_unmultiplied(
                elements_color.r(),
                elements_color.g(),
                elements_color.b(),
                128,
            ),
        )
    };
    let tint = if el_flash > 0.001 {
        let f = el_flash.clamp(0.0, 1.0);
        let lerp_u8 = |base: u8, target: u8| -> u8 {
            (base as f32 + (target as f32 - base as f32) * f).round() as u8
        };
        Color32::from_rgba_unmultiplied(
            lerp_u8(base_tint.r(), 255),
            lerp_u8(base_tint.g(), 255),
            lerp_u8(base_tint.b(), 255),
            lerp_u8(base_tint.a(), 255),
        )
    } else {
        base_tint
    };
    paint_unity_diamond_rotated(
        painter,
        center,
        width * el_scale,
        height * el_scale,
        -el_rotation_deg.to_radians(),
        tint.linear_multiply(opacity),
        name,
        alpha,
    );
}

/// Deterministic 1:1 world-scale rendering of Unity's `BackgroundParticles`, `bg.rain`, and `bg.particles.burst`.
#[allow(clippy::too_many_arguments)]
pub fn draw_unity_background_particles_and_rain(
    painter: &Painter,
    rect: Rect,
    ppu: f32,
    cur_time: f32,
    elements_color: Color32,
    is_particles_active: bool,
    is_rain_active: bool,
    burst_events: &[(i64, f32)],
) {
    let hash_u32 = |mut x: u32| -> u32 {
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^= x >> 16;
        x
    };
    let rand01 = |seed: u32| -> f32 { (hash_u32(seed) & 0x00ff_ffff) as f32 / 16_777_215.0 };

    // 1. Continuous ambient diamond particles (`BackgroundParticles.cs`)
    if is_particles_active {
        let count = 28u32;
        for i in 0..count {
            let phase = rand01(i * 17 + 3);
            let speed_world = 0.45 + rand01(i * 31 + 7) * 0.75;
            let size_world = 0.08 + rand01(i * 47 + 11) * 0.10;
            let x_norm =
                (rand01(i * 61 + 19) + (cur_time * 0.08 + phase).sin() * 0.04).rem_euclid(1.0);
            let y_norm =
                (phase - cur_time * (speed_world / UNITY_CAMERA_HEIGHT_WORLD)).rem_euclid(1.0);
            let pos = Pos2::new(
                rect.left() + x_norm * rect.width(),
                rect.top() + y_norm * rect.height(),
            );
            let fade = (1.0 - (2.0 * y_norm - 1.0).abs()).clamp(0.0, 1.0);
            let alpha = (fade * 95.0) as u8;
            let c = Color32::from_rgba_unmultiplied(
                elements_color.r(),
                elements_color.g(),
                elements_color.b(),
                alpha,
            );
            let s = (size_world * ppu).max(2.0);
            paint_unity_diamond(
                painter,
                pos,
                s,
                s,
                c,
                "Unity/SolidDiamond",
                include_bytes!("../assets/unity/SolidDiamond.alpha"),
            );
        }
    }

    // 2. Stylized diagonal rain (`BackgroundEffectManager.CreateRainParticleSystem`: rainAngle = -22 deg)
    if is_rain_active {
        let angle_rad = (-22.0f32).to_radians();
        let dir = vec2(-angle_rad.sin(), angle_rad.cos());
        let streak_len = 0.72 * ppu;
        let stroke_w = (0.018 * ppu).max(1.2);
        let rain_col = Color32::from_rgba_unmultiplied(
            elements_color.r().saturating_add(30),
            elements_color.g().saturating_add(30),
            elements_color.b().saturating_add(30),
            140,
        );
        for i in 0..45u32 {
            let seed_x = rand01(i * 97 + 13);
            let seed_y = rand01(i * 131 + 29);
            let speed = 4.2 + rand01(i * 53 + 41) * 1.4;
            let prog = (seed_y + cur_time * speed).rem_euclid(1.0);
            let x = (rect.left()
                + ((seed_x * 1.3 - 0.15) * rect.width() + dir.x * prog * rect.height())
                    .rem_euclid(rect.width().max(1.0)))
            .clamp(rect.left(), rect.right());
            let y = rect.top() + prog * (rect.height() + streak_len) - streak_len;
            let p0 = Pos2::new(x, y);
            let p1 = p0 + dir * streak_len;
            painter.line_segment([p0, p1], Stroke::new(stroke_w, rain_col));
        }
    }

    // 3. Radial particle bursts (`bg.particles.burst`: 65 particles, lifetime ~0.45..0.95s)
    for &(tick, elapsed) in burst_events {
        let seed_base = (tick as u32).wrapping_mul(2654435761);
        let rx_world = (rand01(seed_base ^ 11) * 2.0 - 1.0) * 2.4;
        let ry_world = (rand01(seed_base ^ 23) * 2.0 - 1.0) * 1.2;
        let burst_center = Pos2::new(
            rect.center().x + rx_world * ppu,
            rect.center().y - ry_world * ppu,
        );
        for i in 0..36u32 {
            let p_seed = seed_base.wrapping_add(i.wrapping_mul(374761393));
            let lifetime = 0.45 + rand01(p_seed ^ 3) * 0.50;
            if elapsed >= lifetime {
                continue;
            }
            let t_norm = (elapsed / lifetime).clamp(0.0, 1.0);
            let angle = rand01(p_seed ^ 7) * std::f32::consts::TAU;
            let speed_world = 2.0 + rand01(p_seed ^ 19) * 3.8;
            let drag = 1.0 - 0.35 * t_norm;
            let dist_world = speed_world * elapsed * drag;
            let gravity_world = 0.5 * 0.6 * elapsed * elapsed;
            let pos = Pos2::new(
                burst_center.x + angle.cos() * dist_world * ppu,
                burst_center.y - angle.sin() * dist_world * ppu + gravity_world * ppu,
            );
            let size_world = (0.08 + rand01(p_seed ^ 31) * 0.14) * (1.0 - t_norm * 0.6);
            let alpha = ((1.0 - t_norm).powi(2) * 235.0) as u8;
            let c = Color32::from_rgba_unmultiplied(
                elements_color.r().max(60),
                elements_color.g().max(60),
                elements_color.b().max(60),
                alpha,
            );
            let s = (size_world * ppu).max(2.0);
            paint_unity_diamond(
                painter,
                pos,
                s,
                s,
                c,
                "Unity/SolidDiamond",
                include_bytes!("../assets/unity/SolidDiamond.alpha"),
            );
        }
    }
}

fn unity_radial_vignette_texture(painter: &Painter, soft: bool) -> egui::TextureHandle {
    let key = if soft {
        "unity-vignette-soft"
    } else {
        "unity-vignette-crisp"
    };
    let id = egui::Id::new(key);
    if let Some(tex) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return tex;
    }
    let size = 256usize;
    let mut pixels = Vec::with_capacity(size * size);
    let inner = if soft { 0.22f32 } else { 0.58f32 };
    let outer = if soft { 1.05f32 } else { 1.08f32 };
    for y in 0..size {
        let ny = (y as f32 / (size - 1) as f32) * 2.0 - 1.0;
        for x in 0..size {
            let nx = (x as f32 / (size - 1) as f32) * 2.0 - 1.0;
            let dist = (nx * nx + ny * ny).sqrt();
            let t = ((dist - inner) / (outer - inner)).clamp(0.0, 1.0);
            let smooth = t * t * (3.0 - 2.0 * t);
            let a = (smooth * 255.0).round() as u8;
            pixels.push(Color32::from_white_alpha(a));
        }
    }
    let tex = painter.ctx().load_texture(
        key,
        egui::ColorImage {
            size: [size, size],
            pixels,
        },
        egui::TextureOptions::LINEAR,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(id, tex.clone()));
    tex
}

pub fn draw_unity_vignette(
    painter: &Painter,
    rect: Rect,
    alpha: f32,
    rgb: [f32; 3],
    smoothness: f32,
) {
    if alpha <= 0.005 {
        return;
    }
    let alpha = alpha.clamp(0.0, 1.0);
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    let soft_weight = ((smoothness.clamp(0.1, 1.0) - 0.1) / 0.9).clamp(0.0, 1.0);
    let crisp_weight = 1.0 - soft_weight;

    if crisp_weight > 0.01 {
        let tex = unity_radial_vignette_texture(painter, false);
        let a = (alpha * crisp_weight * 255.0).round() as u8;
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::from_rgba_unmultiplied(r, g, b, a),
        );
    }
    if soft_weight > 0.01 {
        let tex = unity_radial_vignette_texture(painter, true);
        let a = (alpha * soft_weight * 255.0).round() as u8;
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::from_rgba_unmultiplied(r, g, b, a),
        );
    }
}

fn unity_flash_pattern_texture(
    painter: &Painter,
    pattern: &str,
    layer: usize,
) -> egui::TextureHandle {
    let key = format!("unity-flash-pattern-{pattern}-{layer}");
    let id = egui::Id::new(key.clone());
    if let Some(tex) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return tex;
    }

    let size = 128usize;
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        let ny = y as f32 / (size - 1) as f32;
        for x in 0..size {
            let nx = x as f32 / (size - 1) as f32;
            let w = if pattern == "prism" {
                match layer {
                    0 => (1.0 - (nx / 0.52).clamp(0.0, 1.0)).powf(0.75),
                    1 => (1.0 - ((nx - 0.5).abs() / 0.46).clamp(0.0, 1.0)).powf(0.75),
                    _ => (((nx - 0.48) / 0.52).clamp(0.0, 1.0)).powf(0.75),
                }
            } else {
                let t = match pattern {
                    "gradient_h" => nx,
                    "diagonal" => ((nx + ny) * 0.5).clamp(0.0, 1.0),
                    "radial" => {
                        let dx = nx * 2.0 - 1.0;
                        let dy = ny * 2.0 - 1.0;
                        let dist = (dx * dx + dy * dy).sqrt();
                        let u = (dist / 1.15).clamp(0.0, 1.0);
                        u * u * (3.0 - 2.0 * u)
                    }
                    "split" => ((nx - 0.48) / 0.04).clamp(0.0, 1.0),
                    "bars" => {
                        let band = (ny * 8.0).floor() as i32;
                        if (band & 1) == 0 {
                            0.0
                        } else {
                            1.0
                        }
                    }
                    _ => ny, // "gradient_v"
                };
                if layer == 0 {
                    (1.0 - t).powf(0.68)
                } else {
                    t.powf(0.68)
                }
            };
            let a = (w.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels.push(Color32::from_white_alpha(a));
        }
    }

    let options = if pattern == "bars" {
        egui::TextureOptions::NEAREST
    } else {
        egui::TextureOptions::LINEAR
    };
    let tex = painter.ctx().load_texture(
        key,
        egui::ColorImage {
            size: [size, size],
            pixels,
        },
        options,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(id, tex.clone()));
    tex
}

#[allow(clippy::too_many_arguments)]
pub fn draw_unity_flash(
    painter: &Painter,
    rect: Rect,
    alpha: f32,
    color1: [f32; 3],
    color2: [f32; 3],
    color3: [f32; 3],
    has_color2: bool,
    has_color3: bool,
    mode: &str,
) {
    if alpha <= 0.005 {
        return;
    }
    let alpha = alpha.clamp(0.0, 1.0);
    let to_color32 = |rgb: [f32; 3], a: f32| -> Color32 {
        Color32::from_rgba_unmultiplied(
            (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            (a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    };

    let is_spatial = has_color2
        && matches!(
            mode,
            "gradient_v" | "gradient_h" | "radial" | "split" | "diagonal" | "bars" | "prism"
        );
    if !is_spatial {
        painter.rect_filled(rect, 0.0, to_color32(color1, alpha));
        return;
    }

    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let tex0 = unity_flash_pattern_texture(painter, mode, 0);
    let tex1 = unity_flash_pattern_texture(painter, mode, 1);
    painter.image(tex0.id(), rect, uv, to_color32(color1, alpha));
    painter.image(tex1.id(), rect, uv, to_color32(color2, alpha));
    if mode == "prism" {
        let c3 = if has_color3 { color3 } else { color1 };
        let tex2 = unity_flash_pattern_texture(painter, mode, 2);
        painter.image(tex2.id(), rect, uv, to_color32(c3, alpha));
    }
}

#[inline]
fn noise_hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn unity_noise_grain_texture(painter: &Painter, tier: usize) -> egui::TextureHandle {
    let key = match tier {
        0 => "unity-noise-grain-tier0",
        1 => "unity-noise-grain-tier1",
        _ => "unity-noise-grain-tier2",
    };
    let id = egui::Id::new(key);
    if let Some(tex) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return tex;
    }

    let size = 256usize;
    let mut pixels = Vec::with_capacity(size * size);
    let thresh = match tier {
        0 => 0.85f32,
        1 => 0.72f32,
        _ => 0.50f32,
    };
    let seed = 0x85EB_CA6Bu32 ^ ((tier as u32).wrapping_mul(0x9E37_79B9));
    for y in 0..size {
        for x in 0..size {
            let h = noise_hash_u32(
                (x as u32)
                    .wrapping_mul(747_796_405)
                    .wrapping_add((y as u32).wrapping_mul(2_891_336_453))
                    ^ seed,
            );
            let r01 = (h & 0xFFFF) as f32 / 65535.0;
            let a = if r01 < thresh {
                0u8
            } else {
                let t = ((r01 - thresh) / (1.0 - thresh)).clamp(0.0, 1.0);
                (t * t * 235.0).round() as u8
            };
            pixels.push(Color32::from_white_alpha(a));
        }
    }

    let tex = painter.ctx().load_texture(
        key,
        egui::ColorImage {
            size: [size, size],
            pixels,
        },
        egui::TextureOptions::NEAREST,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(id, tex.clone()));
    tex
}

fn unity_noise_band_texture(painter: &Painter, is_glitch: bool) -> egui::TextureHandle {
    let key = if is_glitch {
        "unity-noise-bands-glitch"
    } else {
        "unity-noise-bands-scan"
    };
    let id = egui::Id::new(key);
    if let Some(tex) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return tex;
    }

    let size = 256usize;
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        let scan_a: i32 = if (y % 3) == 0 { 115 } else { 0 };
        let row_h = noise_hash_u32(((y / 4) as u32).wrapping_mul(2_654_435_761) ^ 0x9E37_79B9);
        let band_a: i32 = if (row_h & 15) < 3 {
            95 + ((row_h >> 8) & 95) as i32
        } else {
            0
        };
        let slice_h = noise_hash_u32(((y / 3) as u32).wrapping_mul(1_664_525) ^ 0x27D4_EB2F);

        for x in 0..size {
            let a = if is_glitch {
                let bx = (x / 16) as u32;
                let by = (y / 6) as u32;
                let bh = noise_hash_u32(
                    bx.wrapping_mul(747_796_405)
                        .wrapping_add(by.wrapping_mul(2_891_336_453))
                        ^ 0xC2B2_AE35,
                );
                if (bh & 31) < 5 {
                    (140 + ((bh >> 8) & 105)).min(255) as u8
                } else if (slice_h & 31) < 3 && ((x + ((slice_h >> 8) as usize & 63)) % 48) < 34 {
                    165u8
                } else {
                    0u8
                }
            } else {
                let hx = noise_hash_u32(
                    ((x / 8) as u32)
                        .wrapping_mul(747_796_405)
                        .wrapping_add((y as u32).wrapping_mul(2_891_336_453))
                        ^ 0x9E37_79B9,
                );
                let streak = 0.55 + ((hx & 0xFF) as f32 / 255.0) * 0.45;
                (((scan_a.max(band_a) as f32) * streak).round() as i32).clamp(0, 255) as u8
            };
            pixels.push(Color32::from_white_alpha(a));
        }
    }

    let tex = painter.ctx().load_texture(
        key,
        egui::ColorImage {
            size: [size, size],
            pixels,
        },
        egui::TextureOptions::LINEAR,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(id, tex.clone()));
    tex
}

/// Signed film grain: white pixels lighten, black pixels darken, so the average
/// brightness is kept (zero-mean) like Unity's per-pixel pass. The canvas cannot
/// read the pixels underneath, so the midtone weighting is not reproduced.
fn film_grain_texture(painter: &Painter, smooth: bool) -> egui::TextureHandle {
    let key = if smooth { "film-grain-smooth" } else { "film-grain-rough" };
    let id = egui::Id::new(key);
    if let Some(tex) = painter
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
    {
        return tex;
    }
    let size = 256usize;
    let mut pixels = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let base = (x as u32)
                .wrapping_mul(747_796_405)
                .wrapping_add((y as u32).wrapping_mul(2_891_336_453));
            let sum: f32 = [0x68E3_1DA4u32, 0xB529_7A4D, 0x1B56_C4E9]
                .iter()
                .map(|salt| (noise_hash_u32(base ^ salt) & 0xFFFF) as f32 / 65535.0)
                .sum();
            let g = sum * (2.0 / 3.0) - 1.0; // roughly gaussian in [-1, 1]
            let a = (g.abs() * 2.2).min(1.0);
            let a8 = (a * 255.0).round() as u8;
            pixels.push(if g >= 0.0 {
                Color32::from_white_alpha(a8)
            } else {
                Color32::from_black_alpha(a8)
            });
        }
    }
    let options = egui::TextureOptions {
        wrap_mode: egui::TextureWrapMode::Repeat,
        ..if smooth {
            egui::TextureOptions::LINEAR
        } else {
            egui::TextureOptions::NEAREST
        }
    };
    let tex = painter.ctx().load_texture(
        key,
        egui::ColorImage {
            size: [size, size],
            pixels,
        },
        options,
    );
    painter
        .ctx()
        .data_mut(|data| data.insert_temp(id, tex.clone()));
    tex
}

#[allow(clippy::too_many_arguments)]
fn draw_film_grain(
    painter: &Painter,
    rect: Rect,
    cur_time: f32,
    alpha: f32,
    tint: [f32; 3],
    roughness: f32,
    scale: f32,
    speed: f32,
) {
    let fps = speed.clamp(0.0, 60.0);
    let frame = if fps <= 0.05 {
        1u32
    } else {
        (cur_time.max(0.0) * fps).floor() as u32
    };
    let h = noise_hash_u32(frame.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    // Same grain size as Unity: 1.5 px per unit of scale at 1080p.
    let cell = (1.5 * scale.clamp(0.25, 4.0)).max(1.0) * (rect.height() / 1080.0);
    let cell = cell.max(0.5);
    let span = vec2(rect.width(), rect.height()) / (256.0 * cell);
    let u = (h & 0xFFFF) as f32 / 65535.0;
    let v = ((h >> 16) & 0xFFFF) as f32 / 65535.0;
    let tex = film_grain_texture(painter, roughness < 0.5);
    let strength = (alpha.clamp(0.0, 1.0) * 0.55).clamp(0.0, 1.0);
    let tint = Color32::from_rgba_unmultiplied(
        (tint[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (tint[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (tint[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (strength * 255.0).round() as u8,
    );
    painter.image(
        tex.id(),
        rect,
        Rect::from_min_size(Pos2::new(u, v), span),
        tint,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_unity_noise(
    painter: &Painter,
    rect: Rect,
    cur_time: f32,
    alpha: f32,
    color1: [f32; 3],
    color2: [f32; 3],
    has_color2: bool,
    blend: &str,
    mode: &str,
    density: f32,
    scale: f32,
    speed: f32,
    bands: f32,
) {
    if alpha <= 0.005 {
        return;
    }
    if mode == "film" {
        draw_film_grain(painter, rect, cur_time, alpha, color1, density, scale, speed);
        return;
    }
    let alpha = alpha.clamp(0.0, 1.0);
    let density = density.clamp(0.05, 1.0);
    let scale = scale.clamp(0.25, 4.0);
    let fps = speed.clamp(0.0, 60.0);
    let bands = bands.clamp(0.0, 1.0);

    let tier = if density < 0.32 {
        0
    } else if density < 0.68 {
        1
    } else {
        2
    };
    let density_gain = (0.35 + density * 0.85).clamp(0.25, 1.20);
    let frame = if fps <= 0.05 {
        1u32
    } else {
        (cur_time.max(0.0) * fps).floor() as u32
    };

    let span_u = (0.58 / scale.sqrt()).clamp(0.16, 0.88);
    let span_v = (0.38 / scale.sqrt()).clamp(0.12, 0.88);
    let h1 = noise_hash_u32(frame.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    let h2 = noise_hash_u32(frame.wrapping_mul(22_695_477).wrapping_add(747_796_405));
    let h3 = noise_hash_u32(frame.wrapping_mul(2_891_336_453).wrapping_add(314_159_265));

    let u1 = ((h1 & 0xFFFF) as f32 / 65535.0) * (1.0 - span_u);
    let v1 = (((h1 >> 16) & 0xFFFF) as f32 / 65535.0) * (1.0 - span_v);
    let u2 = ((h2 & 0xFFFF) as f32 / 65535.0) * (1.0 - span_u);
    let v2 = (((h2 >> 16) & 0xFFFF) as f32 / 65535.0) * (1.0 - span_v);
    let u3 = ((h3 & 0xFFFF) as f32 / 65535.0) * (1.0 - span_u);
    let v3 = (((h3 >> 16) & 0xFFFF) as f32 / 65535.0) * (1.0 - span_v);

    let lerp_rgb = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };

    let (col_primary, col_secondary, col_bands) = if !has_color2 {
        (color1, color1, color1)
    } else {
        match blend {
            "alternate" | "strobe" => {
                if (frame & 1) == 0 {
                    (color1, color1, color2)
                } else {
                    (color2, color2, color1)
                }
            }
            "pulse" | "fade" => {
                let t = (cur_time * 3.0).sin() * 0.5 + 0.5;
                let c1 = lerp_rgb(color1, color2, t);
                let c2 = lerp_rgb(color2, color1, t);
                (c1, c2, c2)
            }
            "bands" => (color1, color1, color2),
            _ => (color1, color2, color2), // "mix" bicolor simultaneous
        }
    };

    let to_color32 = |rgb: [f32; 3], a: f32| -> Color32 {
        Color32::from_rgba_unmultiplied(
            (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            (a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    };

    let grain_weight = match mode {
        "scanlines" => 0.35,
        "glitch" => 0.65,
        "film" => 0.5,
        _ => 1.0,
    };
    let primary_a = (alpha * density_gain * grain_weight * 0.58).clamp(0.0, 1.0);
    let secondary_a = (alpha * density_gain * grain_weight * if has_color2 { 0.52 } else { 0.38 })
        .clamp(0.0, 1.0);
    let effective_bands = match mode {
        "scanlines" => bands.max(0.70),
        "glitch" | "combined" => bands.max(0.55),
        "static" => bands.max(0.35),
        // For film, `bands` is the color-noise amount: no TV bands in the canvas approximation.
        "film" => 0.0,
        _ => bands,
    };
    let band_a = (alpha * effective_bands * 0.62).clamp(0.0, 1.0);

    let grain_tex = unity_noise_grain_texture(painter, tier);
    if primary_a > 0.005 {
        painter.image(
            grain_tex.id(),
            rect,
            Rect::from_min_max(Pos2::new(u1, v1), Pos2::new(u1 + span_u, v1 + span_v)),
            to_color32(col_primary, primary_a),
        );
    }
    if secondary_a > 0.005 {
        painter.image(
            grain_tex.id(),
            rect,
            Rect::from_min_max(Pos2::new(u2, v2), Pos2::new(u2 + span_u, v2 + span_v)),
            to_color32(col_secondary, secondary_a),
        );
    }
    if band_a > 0.005 {
        let is_glitch = mode == "glitch" || mode == "combined";
        let band_tex = unity_noise_band_texture(painter, is_glitch);
        painter.image(
            band_tex.id(),
            rect,
            Rect::from_min_max(Pos2::new(u3, v3), Pos2::new(u3 + span_u, v3 + span_v)),
            to_color32(col_bands, band_a),
        );
    }
}

/// Unity's key prompt is a single letter below the receptor, without keycap art.
pub fn draw_unity_key_label(painter: &Painter, center: Pos2, label: &str, pressed: bool) {
    draw_unity_key_label_opacity(painter, center, label, pressed, 1.0);
}
pub fn draw_unity_key_label_opacity(
    painter: &Painter,
    center: Pos2,
    label: &str,
    pressed: bool,
    opacity: f32,
) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.0),
        (if pressed {
            Color32::WHITE
        } else {
            Color32::from_rgba_unmultiplied(217, 230, 250, 217)
        })
        .linear_multiply(opacity),
    );
}
/// Unity holds are narrow translucent lines: 40% alpha near the head and 15%
/// at the far end. No cap, outline or extra glow is part of the hold itself.
pub fn draw_hold_ribbon(
    painter: &Painter,
    top_y: f32,
    bottom_y: f32,
    lane_center_x: f32,
    ribbon_width: f32,
    is_selected: bool,
    color: Color32,
) {
    if bottom_y <= top_y {
        return;
    }
    let hw = ribbon_width * 0.5;
    let rgba = color.to_srgba_unmultiplied();
    let upper = Color32::from_rgba_unmultiplied(
        rgba[0],
        rgba[1],
        rgba[2],
        (38.0 * rgba[3] as f32 / 255.0) as u8,
    );
    let lower = Color32::from_rgba_unmultiplied(
        rgba[0],
        rgba[1],
        rgba[2],
        (102.0 * rgba[3] as f32 / 255.0) as u8,
    );
    let mut mesh = egui::Mesh::default();
    for (position, tint) in [
        (Pos2::new(lane_center_x - hw, top_y), upper),
        (Pos2::new(lane_center_x + hw, top_y), upper),
        (Pos2::new(lane_center_x + hw, bottom_y), lower),
        (Pos2::new(lane_center_x - hw, bottom_y), lower),
    ] {
        mesh.colored_vertex(position, tint);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
    if is_selected {
        painter.rect_stroke(
            Rect::from_min_max(
                Pos2::new(lane_center_x - hw - 2.0, top_y),
                Pos2::new(lane_center_x + hw + 2.0, bottom_y),
            ),
            0.0,
            Stroke::new(1.0_f32, Color32::from_rgb(0, 229, 255)),
        );
    }
}
/// Draws a measure badge pill on the left side of the track
pub fn draw_measure_badge(
    painter: &Painter,
    badge_right: Pos2,
    measure_num: i64,
    bpm: f32,
    time_sec: f32,
) -> Rect {
    let mins = (time_sec / 60.0).floor() as i32;
    let secs = time_sec % 60.0;
    let layout = |label: String| {
        painter.layout_no_wrap(
            label,
            FontId::monospace(10.0),
            Color32::from_rgb(0xE8, 0xF4, 0xFA),
        )
    };
    let mut galley = layout(format!("{bpm:.1} BPM • M{measure_num} {mins:02}:{secs:05.2}"));
    let mut padding = 16.0;
    if badge_right.x - galley.size().x - padding < painter.clip_rect().left() {
        // On a phone the full label would cover the first lanes.
        galley = layout(format!("M{measure_num}"));
        padding = 8.0;
    }
    let size = vec2(galley.size().x + padding, 22.0);
    let badge_rect = Rect::from_min_size(
        Pos2::new(
            (badge_right.x - size.x).max(painter.clip_rect().left()),
            badge_right.y - size.y * 0.5,
        ),
        size,
    );
    painter.rect_filled(
        badge_rect,
        4.0,
        Color32::from_rgba_premultiplied(12, 16, 24, 235),
    );
    painter.rect_stroke(
        badge_rect,
        4.0,
        Stroke::new(1.0_f32, Color32::from_rgb(0x01, 0xD9, 0xFA)),
    );

    painter.galley(
        badge_rect.center() - galley.size() * 0.5,
        galley,
        Color32::from_rgb(0xE8, 0xF4, 0xFA),
    );
    badge_rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_time_range_covers_future_above_and_past_below_playhead() {
        // An asymmetric viewport catches the former swapped top/bottom ranges:
        // there are 380 px of future above the receptor, 120 px of past below.
        let rect = Rect::from_min_max(Pos2::new(30.0, 20.0), Pos2::new(530.0, 520.0));
        let (start, end) = visible_note_times(10.0, rect, 400.0, 100.0);
        assert!((start - 8.8).abs() < 0.0001);
        assert!((end - 13.8).abs() < 0.0001);
        assert!((400.0 - (start - 10.0) * 100.0 - rect.bottom()).abs() < 0.001);
        assert!((400.0 - (end - 10.0) * 100.0 - rect.top()).abs() < 0.001);
    }

    #[test]
    fn grid_range_preserves_negative_time_for_charts_with_audio_offset() {
        let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(600.0, 500.0));
        let (start, end) = visible_note_times(0.0, rect, 400.0, 100.0);
        assert_eq!(start, -1.0);
        assert_eq!(end, 4.0);
    }
}
