use editor_core::document::ProjectDocument;
use editor_core::effects::{parse_event_string, BgEffect, EffectCategory, ElEffect, LegacyEffect};
use editor_timing::converter::TimingEngine;

#[derive(Debug, Clone)]
pub struct ApproachingNote {
    pub lane: u32,
    pub time: f32,
    pub length_seconds: f32,
    pub is_hold: bool,
    /// Distance factor: 0.0 is at receptor line, 1.0 is at top of track
    pub y_factor: f32,
    /// For hold notes: length in terms of screen height factor
    pub hold_height_factor: f32,
    /// True if currently passing or being held at the receptor line
    pub is_active_hold: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveWordPreview {
    pub text: String,
    pub is_active: bool,
    pub progress: f32, // 0.0 to 1.0
}

#[derive(Debug, Clone)]
pub struct ActiveLyricsPreview {
    pub line_text: String,
    pub words: Vec<ActiveWordPreview>,
}

#[derive(Debug, Clone)]
pub struct PreviewState {
    pub current_time: f32,
    pub bg_color: [f32; 4],
    pub has_bg_color_override: bool,
    pub el_color: [f32; 4],
    pub element_opacity: [f32; 8],
    pub element_distortion: [f32; 8],
    pub background_distortion: f32,
    pub distortion_frequency: f32,
    pub distortion_speed: f32,
    pub blackout: f32,
    pub screen_effects: [f32; 6],
    pub particle_style: u8,
    pub particle_opacity: f32,
    pub particle_emission: f32,
    pub rain_rate: f32,
    pub element_scale: [f32; 8],
    pub element_rotation: [f32; 8],
    pub element_flash: [f32; 8],
    pub element_shake: [(f32, f32); 8],
    pub flash_alpha: f32,
    pub flash_color: [f32; 3],
    pub flash_color2: [f32; 3],
    pub flash_color3: [f32; 3],
    pub flash_has_color2: bool,
    pub flash_has_color3: bool,
    pub flash_mode: String,
    pub vignette_alpha: f32,
    pub vignette_color: [f32; 3],
    pub vignette_smoothness: f32,
    pub noise_alpha: f32,
    pub noise_color: [f32; 3],
    pub noise_color2: [f32; 3],
    pub noise_has_color2: bool,
    pub noise_blend: String,
    pub noise_mode: String,
    pub noise_density: f32,
    pub noise_scale: f32,
    pub noise_speed: f32,
    pub noise_bands: f32,
    /// Camera shake offset in Unity world units (1.0 world unit = 1/4 of screen height at base ortho size 2.0).
    pub shake_offset: (f32, f32),
    /// Camera Z rotation offset in degrees from shake (`rot` / `all` axis).
    pub shake_rotation_deg: f32,
    /// Effective orthographic size of the camera (base = 2.0).
    pub camera_ortho_size: f32,
    /// Effective camera zoom multiplier (`2.0 / camera_ortho_size`).
    pub camera_zoom: f32,
    /// HUD scale multiplier from camera bop (`1.0 + hud_bop`).
    pub hud_bop_scale: f32,
    /// Receptor element scale multiplier from `el.pulse` (base = 1.0, peak = 1.3).
    pub el_scale: f32,
    /// Receptor element Z rotation in degrees from `el.spin` (peak = 30.0).
    pub el_rotation_deg: f32,
    /// Receptor element white flash blend factor `[0.0, 1.0]` from `el.flash`.
    pub el_flash: f32,
    /// Receptor element shake offset in Unity world units from `el.shake`.
    pub el_shake_offset: (f32, f32),
    /// Active `bg.particles.burst` events as `(seed_tick, elapsed_seconds)`.
    pub burst_events: Vec<(i64, f32)>,
    pub is_rain_active: bool,
    pub is_particles_active: bool,
    pub approaching_notes: Vec<ApproachingNote>,
    pub active_lyrics: Option<ActiveLyricsPreview>,
}

#[inline]
fn triangle(t: f32) -> f32 {
    1.0 - (2.0 * t.clamp(0.0, 1.0) - 1.0).abs()
}

/// Exact port of `ElementEffectReceiver.PreviewNoise(long seed, double time)` in Unity C#.
#[inline]
fn preview_noise(seed: i64, time: f64) -> (f32, f32) {
    let frame = (time * 60.0).floor() as i64;
    let mut value = (seed
        .wrapping_mul(73856093)
        .wrapping_add(frame.wrapping_mul(19349663))) as u32;
    value ^= value << 13;
    value ^= value >> 17;
    value ^= value << 5;
    let x = (value & 65535) as f32 / 32767.5 - 1.0;
    let y = (value >> 16) as f32 / 32767.5 - 1.0;
    (x, y)
}

fn bpm_at_seconds(doc: &ProjectDocument, timing: &TimingEngine, t: f64) -> f32 {
    let mut bpm = 120.0f32;
    for change in &doc.bpm_changes {
        let change_sec = timing.tick_to_seconds(change.tick) as f64;
        if change_sec > t {
            break;
        }
        bpm = change.bpm;
    }
    bpm
}

/// Exact port of `BackgroundEffectManager.AddContinuousPreviewBop` in Unity C#.
#[allow(clippy::too_many_arguments)]
fn add_continuous_preview_bop(
    doc: &ProjectDocument,
    timing: &TimingEngine,
    start: f64,
    end: f64,
    time: f64,
    interval: i32,
    intensity: f32,
    bop: &mut f32,
    hud_bop: &mut f32,
) {
    const BOP_DECAY_SPEED: f32 = 7.0;
    const BOP_INTENSITY: f32 = 0.15;
    const HUD_BOP_INTENSITY: f32 = 0.03;

    let interval = interval.max(1);
    let from = start.max(time - 3.0);
    let mut step = (from * 120.0).ceil() as i64;
    let end_step = (end * 120.0).floor() as i64;
    while step <= end_step {
        let t = step as f64 / 120.0;
        let bpm = bpm_at_seconds(doc, timing, t) as f64;
        let beat = (t * bpm / 60.0).floor() as i32;
        let prev_beat = ((t - 1.0 / 120.0) * bpm / 60.0).floor() as i32;
        if beat > prev_beat && beat % interval == 0 {
            let decay = (-BOP_DECAY_SPEED * (time - t) as f32).exp() * intensity;
            *bop += BOP_INTENSITY * decay;
            *hud_bop = HUD_BOP_INTENSITY * decay;
        }
        step += 1;
    }
}

#[derive(Debug, Clone)]
struct EvaluatedFlash {
    alpha: f32,
    color1: [f32; 3],
    color2: [f32; 3],
    color3: [f32; 3],
    has_color2: bool,
    has_color3: bool,
    mode: String,
}

fn evaluate_flash_cfg(cfg: &editor_core::effects::FlashConfig, elapsed: f32) -> EvaluatedFlash {
    let dur = cfg.duration.unwrap_or(0.3).max(0.01);
    let max_alpha = cfg.alpha.unwrap_or(0.95).clamp(0.0, 1.0);
    if elapsed < 0.0 || elapsed >= dur {
        return EvaluatedFlash {
            alpha: 0.0,
            color1: [1.0, 1.0, 1.0],
            color2: [1.0, 1.0, 1.0],
            color3: [1.0, 1.0, 1.0],
            has_color2: false,
            has_color3: false,
            mode: "fade".to_string(),
        };
    }
    let progress = (elapsed / dur).clamp(0.0, 1.0);
    let decay_factor = match cfg.decay.as_deref() {
        Some("linear") => 1.0 - progress,
        Some("exp") | Some("exponential") => (-5.0 * progress).exp(),
        Some("double") => {
            let p2 = (progress * 2.0).fract();
            1.0 - p2 * (2.0 - p2)
        }
        Some("triple") => {
            let p3 = (progress * 3.0).fract();
            1.0 - p3 * (2.0 - p3)
        }
        Some("swell") => {
            if progress < 0.35 {
                progress / 0.35
            } else {
                1.0 - (progress - 0.35) / 0.65
            }
        }
        _ => 1.0 - progress * (2.0 - progress), // smooth quad
    };
    let mut alpha = (max_alpha * decay_factor).clamp(0.0, 1.0);
    let speed = cfg.speed.unwrap_or(20.0).clamp(1.0, 60.0);
    let mode = cfg.mode.clone().unwrap_or_else(|| "fade".to_string());

    let c1_rgba = parse_hex_color(
        cfg.color.as_deref().unwrap_or("#FFFFFF"),
        [1.0, 1.0, 1.0, 1.0],
    );
    let c1 = [c1_rgba[0], c1_rgba[1], c1_rgba[2]];
    let (has_c2, c2) = if let Some(ref c2_hex) = cfg.color2 {
        let parsed = parse_hex_color(c2_hex, c1_rgba);
        (true, [parsed[0], parsed[1], parsed[2]])
    } else {
        (false, c1)
    };
    let (has_c3, c3) = if let Some(ref c3_hex) = cfg.color3 {
        let parsed = parse_hex_color(c3_hex, [1.0, 0.0, 0.5, 1.0]);
        (true, [parsed[0], parsed[1], parsed[2]])
    } else {
        (false, c2)
    };

    let lerp3 = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
        let t = t.clamp(0.0, 1.0);
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };

    let is_spatial = matches!(
        mode.as_str(),
        "gradient_v" | "gradient_h" | "radial" | "split" | "diagonal" | "bars" | "prism"
    );

    if is_spatial {
        return EvaluatedFlash {
            alpha: alpha.clamp(0.0, 1.0),
            color1: c1,
            color2: c2,
            color3: c3,
            has_color2: has_c2,
            has_color3: has_c3,
            mode,
        };
    }

    let final_rgb = if has_c2 {
        match mode.as_str() {
            "strobe" => {
                let step = (elapsed * speed).floor() as i32;
                if has_c3 {
                    match step.rem_euclid(3) {
                        0 => c1,
                        1 => c2,
                        _ => c3,
                    }
                } else if step.rem_euclid(2) == 0 {
                    c1
                } else {
                    c2
                }
            }
            "wave" | "pulse" => {
                let w = (elapsed * speed * 0.6).sin() * 0.5 + 0.5;
                if has_c3 {
                    if w < 0.5 {
                        lerp3(c1, c2, w * 2.0)
                    } else {
                        lerp3(c2, c3, (w - 0.5) * 2.0)
                    }
                } else {
                    lerp3(c1, c2, w)
                }
            }
            "tricolor" => {
                if progress < 0.5 {
                    lerp3(c1, c2, progress * 2.0)
                } else {
                    lerp3(c2, c3, (progress - 0.5) * 2.0)
                }
            }
            "black" => {
                if progress < 0.5 {
                    lerp3(c1, c2, progress * 2.0)
                } else {
                    c2
                }
            }
            _ => {
                if has_c3 {
                    if progress < 0.5 {
                        lerp3(c1, c2, progress * 2.0)
                    } else {
                        lerp3(c2, c3, (progress - 0.5) * 2.0)
                    }
                } else if cfg.decay.as_deref() == Some("double") && progress >= 0.5 {
                    c2
                } else {
                    lerp3(c1, c2, progress)
                }
            }
        }
    } else {
        if mode == "strobe" {
            let step = (elapsed * speed).floor() as i32;
            if step % 2 == 1 {
                alpha *= 0.15;
            }
        }
        c1
    };

    EvaluatedFlash {
        alpha: alpha.clamp(0.0, 1.0),
        color1: final_rgb,
        color2: c2,
        color3: c3,
        has_color2: has_c2,
        has_color3: has_c3,
        mode,
    }
}

/// Exact port of `BackgroundEffectManager.EvaluateShakeOffset` in Unity C#.
/// Returns `(offset_x_world, offset_y_world, rotation_deg)`.
#[allow(clippy::approx_constant)]
fn evaluate_shake_cfg(cfg: &editor_core::effects::ShakeConfig, elapsed: f32) -> (f32, f32, f32) {
    const DEFAULT_SHAKE_MAGNITUDE: f32 = 0.15;
    const DEFAULT_SHAKE_DURATION: f32 = 0.35;
    const DEFAULT_SHAKE_FREQUENCY: f32 = 30.0;

    let dur = cfg.duration.unwrap_or(DEFAULT_SHAKE_DURATION).max(0.01);
    if elapsed < 0.0 || elapsed >= dur {
        return (0.0, 0.0, 0.0);
    }
    let intensity_mult = cfg.intensity.unwrap_or(1.0).max(0.01);
    let total_mag = DEFAULT_SHAKE_MAGNITUDE * intensity_mult;
    let freq = cfg.frequency.unwrap_or(DEFAULT_SHAKE_FREQUENCY).max(1.0);
    let axis = cfg.axis.as_deref().unwrap_or("xy");
    let progress = (elapsed / dur).clamp(0.0, 1.0);

    let decay_factor = match cfg.decay.as_deref() {
        Some("smooth") => 1.0 - progress * (2.0 - progress),
        Some("exp") | Some("exponential") => (-4.0 * progress).exp(),
        Some("none") | Some("constant") => 1.0,
        _ => 1.0 - progress, // linear (C# default)
    };

    let current_mag = total_mag * decay_factor;
    let t_freq = elapsed * freq;

    let nx = (t_freq * 6.28318).sin() * 0.7 + (t_freq * 14.137).sin() * 0.3;
    let ny = (t_freq * 7.53982).cos() * 0.7 + (t_freq * 16.964).cos() * 0.3;
    let n_rot = (t_freq * 5.0265).sin();

    let mut x = 0.0;
    let mut y = 0.0;
    let mut rot = 0.0;

    if matches!(axis, "x" | "xy" | "both" | "all" | "horizontal") {
        x = nx * current_mag;
    }
    if matches!(axis, "y" | "xy" | "both" | "all" | "vertical") {
        y = ny * current_mag;
    }
    if matches!(axis, "rot" | "all" | "rotation" | "tilt") {
        rot = n_rot * (current_mag * 15.0);
    }

    (x, y, rot)
}

fn evaluate_vignette_cfg(
    cfg: &editor_core::effects::VignetteConfig,
    elapsed: f32,
    continuous: bool,
) -> (f32, [f32; 3], f32) {
    let max_alpha = cfg.intensity.unwrap_or(0.80).clamp(0.0, 1.0);
    let smoothness = cfg.smoothness.unwrap_or(0.65).clamp(0.1, 1.0);
    let c = parse_hex_color(
        cfg.color.as_deref().unwrap_or("#000000"),
        [0.0, 0.0, 0.0, 1.0],
    );
    let rgb = [c[0], c[1], c[2]];
    if continuous {
        return (max_alpha, rgb, smoothness);
    }
    let dur = cfg.duration.unwrap_or(0.60).max(0.01);
    if elapsed < 0.0 || elapsed >= dur {
        return (0.0, rgb, smoothness);
    }
    let progress = (elapsed / dur).clamp(0.0, 1.0);
    let decay_factor = match cfg.decay.as_deref() {
        Some("linear") => 1.0 - progress,
        Some("exp") | Some("exponential") => (-4.5 * progress).exp(),
        Some("pulse") => triangle(progress),
        Some("none") | Some("constant") => 1.0,
        _ => 1.0 - progress * (2.0 - progress), // smooth quad
    };
    ((max_alpha * decay_factor).clamp(0.0, 1.0), rgb, smoothness)
}

#[derive(Debug, Clone)]
struct EvaluatedNoise {
    alpha: f32,
    color1: [f32; 3],
    color2: [f32; 3],
    has_color2: bool,
    blend: String,
    mode: String,
    density: f32,
    scale: f32,
    speed: f32,
    bands: f32,
}

fn evaluate_noise_cfg(
    cfg: &editor_core::effects::NoiseConfig,
    elapsed: f32,
    continuous: bool,
) -> EvaluatedNoise {
    let max_alpha = cfg.intensity.unwrap_or(0.22).clamp(0.0, 1.0);
    let mode = cfg.mode.clone().unwrap_or_else(|| "static".to_string());
    let c1 = parse_hex_color(
        cfg.color.as_deref().unwrap_or("#FFFFFF"),
        [1.0, 1.0, 1.0, 1.0],
    );
    let color1 = [c1[0], c1[1], c1[2]];
    let (has_color2, color2) = if let Some(ref c2_hex) = cfg.color2 {
        let c2 = parse_hex_color(c2_hex, [0.0, 1.0, 1.0, 1.0]);
        (true, [c2[0], c2[1], c2[2]])
    } else {
        (false, color1)
    };
    let blend = cfg.blend.clone().unwrap_or_else(|| "mix".to_string());
    let density = cfg.density.unwrap_or(0.45).clamp(0.05, 1.0);
    let scale = cfg.scale.unwrap_or(1.0).clamp(0.25, 4.0);
    let speed = cfg.speed.unwrap_or(24.0).clamp(0.0, 60.0);
    let default_bands = match mode.as_str() {
        "grain" | "film" => 0.0,
        "scanlines" => 0.75,
        "combined" => 0.55,
        "glitch" => 0.65,
        _ => 0.40, // static
    };
    let bands = cfg.bands.unwrap_or(default_bands).clamp(0.0, 1.0);

    let alpha = if continuous {
        max_alpha
    } else {
        let dur = cfg.duration.unwrap_or(0.45).max(0.01);
        if elapsed < 0.0 || elapsed >= dur {
            0.0
        } else {
            let progress = (elapsed / dur).clamp(0.0, 1.0);
            let decay_factor = match cfg.decay.as_deref() {
                Some("linear") => 1.0 - progress,
                Some("exp") | Some("exponential") => (-4.5 * progress).exp(),
                Some("none") | Some("constant") => 1.0,
                _ => 1.0 - progress * (2.0 - progress), // smooth quad
            };
            (max_alpha * decay_factor).clamp(0.0, 1.0)
        }
    };

    EvaluatedNoise {
        alpha,
        color1,
        color2,
        has_color2,
        blend,
        mode,
        density,
        scale,
        speed,
        bands,
    }
}

fn parse_hex_color(hex: &str, default: [f32; 4]) -> [f32; 4] {
    let clean = hex.trim().trim_start_matches('#');
    // Color text is editable. Only ASCII hex is safe to slice by byte offsets.
    if !clean.is_ascii() {
        return default;
    }
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
        }
    } else if clean.len() == 8 {
        if let (Ok(r), Ok(g), Ok(b), Ok(a)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
            u8::from_str_radix(&clean[6..8], 16),
        ) {
            return [
                r as f32 / 255.0,
                g as f32 / 255.0,
                b as f32 / 255.0,
                a as f32 / 255.0,
            ];
        }
    }
    default
}

pub fn evaluate_game_state(
    doc: &ProjectDocument,
    timing: &TimingEngine,
    current_time: f32,
    scroll_speed: f32,
) -> PreviewState {
    const CAM_ORIGINAL_SIZE: f32 = 2.0;
    const ZOOM_DURATION: f32 = 0.25;
    const ZOOM_AMOUNT: f32 = 0.5;
    const STROBE_COUNT: i32 = 4;
    const STROBE_FLASH_DURATION: f32 = 0.06;
    const DEFAULT_FLASH_MAX_ALPHA: f32 = 0.95;
    const BOP_DECAY_SPEED: f32 = 7.0;
    const BOP_INTENSITY: f32 = 0.15;
    const HUD_BOP_INTENSITY: f32 = 0.03;
    const EL_PULSE_SCALE: f32 = 1.3;
    const EL_PULSE_DURATION: f32 = 0.2;
    const EL_SPIN_DEGREES: f32 = 30.0;
    const EL_SPIN_DURATION: f32 = 0.25;
    const EL_FLASH_DURATION: f32 = 0.2;
    const EL_SHAKE_MAGNITUDE: f32 = 0.08;
    const EL_SHAKE_DURATION: f32 = 0.3;

    // 1. Initial default colors
    let mut bg_color = parse_hex_color(&doc.theme_color, [0.0, 0.82, 1.0, 1.0]);
    let mut has_bg_color_override = false;
    let mut el_color = parse_hex_color(&doc.elements_color, [1.0, 1.0, 1.0, 1.0]);
    let mut is_rain_active = false;
    let mut is_particles_active = false;

    let mut flash_alpha = 0.0f32;
    let mut flash_color = [1.0f32, 1.0, 1.0];
    let mut flash_color2 = [1.0f32, 1.0, 1.0];
    let mut flash_color3 = [1.0f32, 1.0, 1.0];
    let mut flash_has_color2 = false;
    let mut flash_has_color3 = false;
    let mut flash_mode = "fade".to_string();
    let mut vignette_alpha = 0.0f32;
    let mut vignette_color = [0.0f32, 0.0, 0.0];
    let mut vignette_smoothness = 0.65f32;
    let mut continuous_vignette: Option<editor_core::effects::VignetteConfig> = None;
    let mut noise_alpha = 0.0f32;
    let mut noise_color = [1.0f32, 1.0, 1.0];
    let mut noise_color2 = [0.0f32, 1.0, 1.0];
    let mut noise_has_color2 = false;
    let mut noise_blend = "mix".to_string();
    let mut noise_mode = "static".to_string();
    let mut noise_density = 0.45f32;
    let mut noise_scale = 1.0f32;
    let mut noise_speed = 24.0f32;
    let mut noise_bands = 0.40f32;
    let mut continuous_noise: Option<editor_core::effects::NoiseConfig> = None;
    let mut total_shake_x = 0.0f32;
    let mut total_shake_y = 0.0f32;
    let mut total_shake_rot = 0.0f32;

    let mut cam_size = CAM_ORIGINAL_SIZE;
    let mut continuous_bop = false;
    let mut continuous_bop_intensity = 1.0f32;
    let mut bop_interval = 2i32;
    let mut bop_segment_start = 0.0f64;
    let mut bop = 0.0f32;
    let mut hud_bop = 0.0f32;

    let mut el_scale = 1.0f32;
    let mut el_rotation_deg = 0.0f32;
    let mut el_flash = 0.0f32;
    let mut el_shake_offset = (0.0f32, 0.0f32);
    let mut burst_events = Vec::new();

    // Edits can move an event without reordering the document. Replay in the
    // same chronological order used by Unity's BeatParser.
    let mut ordered_events: Vec<_> = doc.events.iter().collect();
    ordered_events.sort_by_key(|ev| ev.tick);
    for ev in ordered_events {
        let ev_time = timing.tick_to_seconds(ev.tick);
        if ev_time > current_time {
            break;
        }
        let elapsed = current_time - ev_time;

        let cat = parse_event_string(&ev.event_name);
        match cat {
            EffectCategory::Background(bg) => match bg {
                BgEffect::Color { hex } => {
                    bg_color = parse_hex_color(&hex, bg_color);
                    has_bg_color_override = true;
                }
                BgEffect::RainStart => is_rain_active = true,
                BgEffect::RainStop => is_rain_active = false,
                BgEffect::ParticlesStart => is_particles_active = true,
                BgEffect::ParticlesStop => is_particles_active = false,
                BgEffect::ParticlesBurst => {
                    if (0.0..0.95).contains(&elapsed) {
                        burst_events.push((ev.tick, elapsed));
                    }
                }
                BgEffect::Flash(cfg) => {
                    let dur = cfg.duration.unwrap_or(0.3).max(0.01);
                    if elapsed >= 0.0 && elapsed < dur {
                        let ev_f = evaluate_flash_cfg(&cfg, elapsed);
                        flash_alpha = ev_f.alpha;
                        flash_color = ev_f.color1;
                        flash_color2 = ev_f.color2;
                        flash_color3 = ev_f.color3;
                        flash_has_color2 = ev_f.has_color2;
                        flash_has_color3 = ev_f.has_color3;
                        flash_mode = ev_f.mode;
                    }
                }
                BgEffect::Vignette(cfg) => {
                    let dur = cfg.duration.unwrap_or(0.60).max(0.01);
                    if elapsed >= 0.0 && elapsed < dur {
                        let (a, rgb, s) = evaluate_vignette_cfg(&cfg, elapsed, false);
                        if a >= vignette_alpha {
                            vignette_alpha = a;
                            vignette_color = rgb;
                            vignette_smoothness = s;
                        }
                    }
                }
                BgEffect::VignetteStart(cfg) => {
                    continuous_vignette = Some(cfg);
                }
                BgEffect::VignetteStop => {
                    continuous_vignette = None;
                }
                BgEffect::Noise(cfg) => {
                    let dur = cfg.duration.unwrap_or(0.45).max(0.01);
                    if elapsed >= 0.0 && elapsed < dur {
                        let ev_n = evaluate_noise_cfg(&cfg, elapsed, false);
                        if ev_n.alpha >= noise_alpha {
                            noise_alpha = ev_n.alpha;
                            noise_color = ev_n.color1;
                            noise_color2 = ev_n.color2;
                            noise_has_color2 = ev_n.has_color2;
                            noise_blend = ev_n.blend;
                            noise_mode = ev_n.mode;
                            noise_density = ev_n.density;
                            noise_scale = ev_n.scale;
                            noise_speed = ev_n.speed;
                            noise_bands = ev_n.bands;
                        }
                    }
                }
                BgEffect::NoiseStart(cfg) => {
                    continuous_noise = Some(cfg);
                }
                BgEffect::NoiseStop => {
                    continuous_noise = None;
                }
                BgEffect::Strobe => {
                    let total_strobe_dur = STROBE_COUNT as f32 * STROBE_FLASH_DURATION * 1.5;
                    if elapsed >= 0.0 && elapsed < total_strobe_dur {
                        let cycle = elapsed % (STROBE_FLASH_DURATION * 1.5);
                        flash_color = [1.0, 1.0, 1.0];
                        flash_alpha = if cycle < STROBE_FLASH_DURATION {
                            DEFAULT_FLASH_MAX_ALPHA
                                * 0.9
                                * (1.0 - cycle / STROBE_FLASH_DURATION).powi(2)
                        } else {
                            0.0
                        };
                    }
                }
                BgEffect::Shake(cfg) => {
                    let (sx, sy, srot) = evaluate_shake_cfg(&cfg, elapsed);
                    total_shake_x += sx;
                    total_shake_y += sy;
                    total_shake_rot += srot;
                }
                BgEffect::Zoom => {
                    if (0.0..ZOOM_DURATION).contains(&elapsed) {
                        cam_size =
                            CAM_ORIGINAL_SIZE - ZOOM_AMOUNT * triangle(elapsed / ZOOM_DURATION);
                    }
                }
                BgEffect::Bop { multiplier } => {
                    let mult = multiplier.unwrap_or(1.0);
                    let decay = (-BOP_DECAY_SPEED * elapsed).exp() * mult;
                    bop += BOP_INTENSITY * decay;
                    hud_bop = HUD_BOP_INTENSITY * decay;
                }
                BgEffect::BopStart { multiplier } => {
                    if continuous_bop {
                        add_continuous_preview_bop(
                            doc,
                            timing,
                            bop_segment_start,
                            ev_time as f64,
                            current_time as f64,
                            bop_interval,
                            continuous_bop_intensity,
                            &mut bop,
                            &mut hud_bop,
                        );
                    }
                    continuous_bop = true;
                    bop_segment_start = ev_time as f64;
                    continuous_bop_intensity = multiplier.unwrap_or(1.0);
                }
                BgEffect::BopStop => {
                    if continuous_bop {
                        add_continuous_preview_bop(
                            doc,
                            timing,
                            bop_segment_start,
                            ev_time as f64,
                            current_time as f64,
                            bop_interval,
                            continuous_bop_intensity,
                            &mut bop,
                            &mut hud_bop,
                        );
                    }
                    continuous_bop = false;
                }
                BgEffect::BopInterval { interval } => {
                    if continuous_bop {
                        add_continuous_preview_bop(
                            doc,
                            timing,
                            bop_segment_start,
                            ev_time as f64,
                            current_time as f64,
                            bop_interval,
                            continuous_bop_intensity,
                            &mut bop,
                            &mut hud_bop,
                        );
                    }
                    bop_interval = interval.clamp(1, 16);
                    bop_segment_start = ev_time as f64;
                }
            },
            EffectCategory::Element(el) => match el {
                ElEffect::Color { hex } => {
                    el_color = parse_hex_color(&hex, el_color);
                }
                ElEffect::Pulse => {
                    if (0.0..EL_PULSE_DURATION).contains(&elapsed) {
                        el_scale =
                            1.0 + (EL_PULSE_SCALE - 1.0) * triangle(elapsed / EL_PULSE_DURATION);
                    }
                }
                ElEffect::Spin => {
                    if (0.0..EL_SPIN_DURATION).contains(&elapsed) {
                        el_rotation_deg = EL_SPIN_DEGREES * triangle(elapsed / EL_SPIN_DURATION);
                    }
                }
                ElEffect::Flash => {
                    if (0.0..EL_FLASH_DURATION).contains(&elapsed) {
                        el_flash = (1.0 - elapsed / EL_FLASH_DURATION).clamp(0.0, 1.0);
                    }
                }
                ElEffect::Shake => {
                    if (0.0..EL_SHAKE_DURATION).contains(&elapsed) {
                        let (nx, ny) = preview_noise(ev.tick, current_time as f64);
                        let mag = EL_SHAKE_MAGNITUDE * (1.0 - elapsed / EL_SHAKE_DURATION);
                        el_shake_offset = (nx * mag, ny * mag);
                    }
                }
            },
            EffectCategory::Legacy(leg) => match leg {
                LegacyEffect::ThemeColor { hex } => {
                    bg_color = parse_hex_color(&hex, bg_color);
                    has_bg_color_override = true;
                }
                LegacyEffect::ElementsColor { hex } => el_color = parse_hex_color(&hex, el_color),
                _ => {}
            },
            _ => {}
        }
    }

    if let Some(ref cfg) = continuous_vignette {
        let (a, rgb, s) = evaluate_vignette_cfg(cfg, 0.0, true);
        if a >= vignette_alpha {
            vignette_alpha = a;
            vignette_color = rgb;
            vignette_smoothness = s;
        }
    }
    if let Some(ref cfg) = continuous_noise {
        let ev_n = evaluate_noise_cfg(cfg, 0.0, true);
        if ev_n.alpha >= noise_alpha {
            noise_alpha = ev_n.alpha;
            noise_color = ev_n.color1;
            noise_color2 = ev_n.color2;
            noise_has_color2 = ev_n.has_color2;
            noise_blend = ev_n.blend;
            noise_mode = ev_n.mode;
            noise_density = ev_n.density;
            noise_scale = ev_n.scale;
            noise_speed = ev_n.speed;
            noise_bands = ev_n.bands;
        }
    }

    if continuous_bop {
        add_continuous_preview_bop(
            doc,
            timing,
            bop_segment_start,
            current_time as f64,
            current_time as f64,
            bop_interval,
            continuous_bop_intensity,
            &mut bop,
            &mut hud_bop,
        );
    }

    let camera_ortho_size = (cam_size - bop).max(0.1);
    let camera_zoom = CAM_ORIGINAL_SIZE / camera_ortho_size;
    let hud_bop_scale = 1.0 + hud_bop;
    let shake_offset = (total_shake_x, total_shake_y);
    let shake_rotation_deg = total_shake_rot;

    // 2. Approaching notes for active track
    let mut approaching_notes = Vec::new();
    let travel_window_sec = 2.0 / scroll_speed.max(0.5);

    if let Some(track) = doc.active_track() {
        for note in &track.notes {
            // Match BeatParser's supported lanes, including its open-note
            // mapping. Invalid lanes must not turn into playable lane 4 notes.
            let lane = match note.lane {
                0..=4 => note.lane,
                7 => 0,
                _ => continue,
            };
            let note_start_sec = timing.tick_to_seconds(note.tick);
            let note_len_sec = timing.hold_duration_unity_compat(note.tick, note.length);
            let note_end_sec = note_start_sec + note_len_sec;

            // Is the note visible on screen?
            if note_end_sec >= current_time - 0.2
                && note_start_sec <= current_time + travel_window_sec
            {
                let time_until_hit = note_start_sec - current_time;
                let y_factor = (time_until_hit / travel_window_sec).clamp(-0.5, 1.5);
                let hold_height_factor = (note_len_sec / travel_window_sec).max(0.0);
                let is_active_hold = note.is_hold()
                    && current_time >= note_start_sec
                    && current_time <= note_end_sec;

                approaching_notes.push(ApproachingNote {
                    lane,
                    time: note_start_sec,
                    length_seconds: note_len_sec,
                    is_hold: note.is_hold(),
                    y_factor,
                    hold_height_factor,
                    is_active_hold,
                });
            }
        }
    }

    // 3. Lyrics at current_time
    let mut active_lyrics = None;
    for line in &doc.lyrics.main {
        let line_end = line
            .words
            .last()
            .map(|w| w.time + w.duration + 0.5)
            .unwrap_or(line.time + 3.0);
        if current_time >= line.time - 0.5 && current_time <= line_end {
            let mut words_preview = Vec::new();
            for word in &line.words {
                let is_active =
                    current_time >= word.time && current_time < word.time + word.duration;
                let progress = if current_time < word.time {
                    0.0
                } else if current_time >= word.time + word.duration {
                    1.0
                } else {
                    ((current_time - word.time) / word.duration.max(0.01)).clamp(0.0, 1.0)
                };
                words_preview.push(ActiveWordPreview {
                    text: word.text.clone(),
                    is_active,
                    progress,
                });
            }
            active_lyrics = Some(ActiveLyricsPreview {
                line_text: line.text.clone(),
                words: words_preview,
            });
            break;
        }
    }

    let mut preview = PreviewState {
        current_time,
        bg_color,
        has_bg_color_override,
        el_color,
        element_opacity: [1.0; 8],
        element_distortion: [0.0; 8],
        background_distortion: 0.0,
        distortion_frequency: 18.0,
        distortion_speed: 2.0,
        blackout: 0.0,
        screen_effects: [0.0; 6],
        particle_style: 0,
        particle_opacity: 1.0,
        particle_emission: 1.0,
        rain_rate: 0.0,
        element_scale: [1.0; 8],
        element_rotation: [0.0; 8],
        element_flash: [0.0; 8],
        element_shake: [(0.0, 0.0); 8],
        flash_alpha,
        flash_color,
        flash_color2,
        flash_color3,
        flash_has_color2,
        flash_has_color3,
        flash_mode,
        vignette_alpha,
        vignette_color,
        vignette_smoothness,
        noise_alpha,
        noise_color,
        noise_color2,
        noise_has_color2,
        noise_blend,
        noise_mode,
        noise_density,
        noise_scale,
        noise_speed,
        noise_bands,
        shake_offset,
        shake_rotation_deg,
        camera_ortho_size,
        camera_zoom,
        hud_bop_scale,
        el_scale,
        el_rotation_deg,
        el_flash,
        el_shake_offset,
        burst_events,
        is_rain_active,
        is_particles_active,
        approaching_notes,
        active_lyrics,
    };
    let mut animations: Vec<_> = doc
        .events
        .iter()
        .filter_map(|event| {
            editor_core::keyframes::KeyframeClip::parse(&event.event_name)
                .map(|clip| (event.tick, clip))
        })
        .collect();
    animations.sort_by_key(|(tick, _)| *tick);
    let mut samples = Vec::new();
    for (tick, clip) in animations {
        let age = current_time - timing.tick_to_seconds(tick);
        if age < 0.0 || (!clip.hold && age > clip.duration) {
            continue;
        }
        let sample = clip.sample(age.min(clip.duration));
        // Selection channels are independent: opacity on notes must not erase a receptor clip.
        samples.retain(
            |(previous, _, _): &(editor_core::keyframes::KeyframeClip, _, f32)| {
                if clip.target.selects_elements() {
                    true
                } else {
                    previous.target != clip.target
                }
            },
        );
        samples.push((clip, sample, age));
    }
    for (clip, sample, age) in samples {
        use editor_core::keyframes::Property;
        match clip.target {
            Property::BackgroundColor => {
                preview.bg_color = parse_hex_color(&sample.color, preview.bg_color);
                preview.has_bg_color_override = true;
            }
            Property::ElementsColor => {
                preview.el_color = parse_hex_color(&sample.color, preview.el_color)
            }
            Property::CameraZoom => {
                preview.camera_ortho_size /= sample.value;
                preview.camera_zoom *= sample.value;
            }
            Property::CameraRotation => preview.shake_rotation_deg += sample.value,
            Property::Vignette => {
                preview.vignette_alpha = sample.value;
                if let Some(s) = &clip.settings {
                    preview.vignette_smoothness = s.vignette_softness;
                    if s.use_color { let c = parse_hex_color(&s.color, [0.0,0.0,0.0,1.0]); preview.vignette_color = [c[0],c[1],c[2]]; }
                }
            }
            Property::Noise => {
                preview.noise_alpha = sample.value;
                if let Some(s) = &clip.settings {
                    preview.noise_mode = s.noise_mode.clone(); preview.noise_blend = s.noise_blend.clone();
                    preview.noise_density = s.noise_density; preview.noise_scale = s.noise_scale;
                    preview.noise_speed = s.noise_speed; preview.noise_bands = s.noise_bands;
                    if s.use_color { let c=parse_hex_color(&s.color,[1.0;4]); preview.noise_color=[c[0],c[1],c[2]]; }
                    preview.noise_has_color2 = s.color2_enabled;
                    let c=parse_hex_color(&s.color2,[1.0;4]); preview.noise_color2=[c[0],c[1],c[2]];
                }
            }
            Property::ElementsOpacity | Property::ElementsDistortion => {
                for (index, target) in editor_core::keyframes::ElementTarget::ALL
                    .into_iter()
                    .enumerate()
                {
                    if clip.affects(target) {
                        if clip.target == Property::ElementsOpacity {
                            preview.element_opacity[index] = sample.value;
                        } else {
                            preview.element_distortion[index] = sample.value;
                        }
                    }
                }
                if clip.target == Property::ElementsDistortion {
                    preview.distortion_frequency = clip.frequency;
                    preview.distortion_speed = clip.speed;
                }
            }
            Property::BackgroundDistortion => {
                preview.background_distortion = sample.value;
                preview.distortion_frequency = clip.frequency;
                preview.distortion_speed = clip.speed;
            }
            Property::Blackout => preview.blackout = sample.value,
            Property::Blur => preview.screen_effects[0] = sample.value,
            Property::Pixelate => preview.screen_effects[1] = sample.value,
            Property::Letterbox => preview.screen_effects[2] = sample.value,
            Property::Fisheye => preview.screen_effects[3] = sample.value,
            Property::Glitch => preview.screen_effects[4] = sample.value,
            Property::Glow => preview.screen_effects[5] = sample.value,
            Property::ParticlesStyle => preview.particle_style = sample.value.round() as u8,
            Property::ParticlesOpacity => preview.particle_opacity = sample.value,
            Property::ParticlesEmission => preview.particle_emission = sample.value,
            Property::Rain => preview.rain_rate = sample.value,
            Property::ParticlesBurst => { if age < clip.duration { preview.burst_events.push((clip.settings.as_ref().map_or(7201,|s| s.seed) as i64, age)); } }
            // The native Unity preview samples the loaded audio for this effect.
            Property::AudioSpectrum => {}
            Property::CameraBop => {
                let s=clip.settings.clone().unwrap_or_default();
                let bpm=bpm_at_seconds(doc,timing,current_time as f64);
                let interval=s.bop_interval as f32 * 60.0 / bpm.max(1.0);
                let local=if s.r#repeat { age.rem_euclid(interval) } else { age };
                let impulse=(-s.bop_decay * local).exp() * sample.value;
                preview.camera_ortho_size=(preview.camera_ortho_size-0.15*impulse).max(0.2);
                preview.camera_zoom=2.0/preview.camera_ortho_size;
                preview.hud_bop_scale *= 1.0+s.bop_hud*impulse;
            }
            Property::ElementsPulse | Property::ElementsSpin | Property::ElementsFlash | Property::ElementsShake => {
                let s=clip.settings.clone().unwrap_or_default();
                let phase=if s.r#repeat { (age*clip.speed).fract() } else { (age/clip.duration).clamp(0.0,1.0) };
                let envelope=match s.wave.as_str() { "sine" => (phase*std::f32::consts::PI).sin(), "square" => if phase<0.5 {1.0} else {0.0}, _ => 1.0-(phase*2.0-1.0).abs() };
                for (i,target) in editor_core::keyframes::ElementTarget::ALL.into_iter().enumerate() {
                    if !clip.affects(target) {continue;}
                    match clip.target {
                        Property::ElementsPulse => preview.element_scale[i]=1.0+sample.value*envelope,
                        Property::ElementsSpin => preview.element_rotation[i]=sample.value*envelope,
                        Property::ElementsFlash => preview.element_flash[i]=sample.value*(if s.r#repeat {envelope} else {1.0-phase}),
                        _ => { let p=age*clip.frequency*std::f32::consts::TAU+s.seed as f32*0.01;
                            preview.element_shake[i]=(if clip.axis!=editor_core::keyframes::ShakeAxis::Y {p.sin()*sample.value} else {0.0}, if clip.axis!=editor_core::keyframes::ShakeAxis::X {(p*1.37).sin()*sample.value} else {0.0}); }
                    }
                }
            }
            Property::CameraShake => {
                let phase = current_time * clip.frequency * std::f32::consts::TAU;
                let x = phase.sin() * sample.value * 0.3;
                let y = (phase * 1.37 + 1.1).sin() * sample.value * 0.3;
                use editor_core::keyframes::ShakeAxis;
                if matches!(clip.axis, ShakeAxis::Xy | ShakeAxis::X | ShakeAxis::All) {
                    preview.shake_offset.0 += x;
                }
                if matches!(clip.axis, ShakeAxis::Xy | ShakeAxis::Y | ShakeAxis::All) {
                    preview.shake_offset.1 += y;
                }
                if matches!(clip.axis, ShakeAxis::Rotation | ShakeAxis::All) {
                    preview.shake_rotation_deg += phase.sin() * sample.value * 5.0;
                }
            }
        }
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::{BpmChange, ChartEvent, Note};
    #[test]
    fn screen_effects_and_particles_evaluate_independently_and_reset_after_seeking() {
        use editor_core::keyframes::{KeyframeClip, Property};
        let doc = ProjectDocument {
            events: [
                Property::Blur,
                Property::Pixelate,
                Property::Letterbox,
                Property::Fisheye,
                Property::Glitch,
                Property::Glow,
                Property::ParticlesStyle,
                Property::ParticlesOpacity,
            ]
            .into_iter()
            .map(|property| {
                let mut clip = KeyframeClip::new(property);
                clip.keys.truncate(1);
                clip.keys[0].value = if property == Property::ParticlesStyle {
                    3.0
                } else {
                    0.7
                };
                ChartEvent::new(384, clip.event_name())
            })
            .collect(),
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let active = evaluate_game_state(&doc, &timing, 2.0, 1.0);
        assert_eq!(active.screen_effects, [0.7; 6]);
        assert_eq!(active.particle_style, 3);
        assert_eq!(active.particle_opacity, 0.7);
        for time in [5.01, 0.0, 0.5] {
            let reset = evaluate_game_state(&doc, &timing, time, 1.0);
            assert_eq!(reset.screen_effects, [0.0; 6]);
            assert_eq!(reset.particle_style, 0);
            assert_eq!(reset.particle_opacity, 1.0);
        }
    }
    #[test]
    fn targeted_opacity_distortion_blackout_and_sustained_shake_restore_on_seek() {
        use editor_core::keyframes::{ElementTarget, KeyframeClip, Property, ShakeAxis};
        let mut doc = ProjectDocument::default();
        let mut opacity = KeyframeClip::new(Property::ElementsOpacity);
        opacity.keys.truncate(1);
        opacity.keys[0].value = 0.25;
        opacity.all_elements = false;
        opacity.elements = vec![ElementTarget::Notes];
        let mut receptors = opacity.clone();
        receptors.elements = vec![ElementTarget::Receptors];
        receptors.keys[0].value = 0.6;
        let mut distortion = KeyframeClip::new(Property::ElementsDistortion);
        distortion.keys.truncate(1);
        distortion.keys[0].value = 0.5;
        distortion.all_elements = false;
        distortion.elements = vec![ElementTarget::Lyrics];
        let mut shake = KeyframeClip::new(Property::CameraShake);
        shake.keys.truncate(1);
        shake.keys[0].value = 0.5;
        shake.axis = ShakeAxis::X;
        let mut black = KeyframeClip::new(Property::Blackout);
        black.keys.truncate(1);
        black.keys[0].value = 1.0;
        doc.events = [opacity, receptors, distortion, shake, black]
            .into_iter()
            .map(|c| ChartEvent::new(384, c.event_name()))
            .collect();
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let active = evaluate_game_state(&doc, &timing, 2.137, 1.0);
        assert_eq!(active.element_opacity[0], 0.25);
        assert_eq!(active.element_opacity[1], 0.6);
        assert_eq!(active.element_opacity[2], 1.0);
        assert_eq!(active.element_distortion[7], 0.5);
        assert_eq!(active.element_distortion[0], 0.0);
        assert_eq!(active.blackout, 1.0);
        assert!(active.shake_offset.0.abs() > 0.01);
        assert_eq!(active.shake_offset.1, 0.0);
        for time in [0.0, 5.01, 0.5] {
            let restored = evaluate_game_state(&doc, &timing, time, 1.0);
            assert_eq!(restored.element_opacity, [1.0; 8]);
            assert_eq!(restored.element_distortion, [0.0; 8]);
            assert_eq!(restored.blackout, 0.0);
            assert_eq!(restored.shake_offset, (0.0, 0.0));
        }
    }

    #[test]
    fn keyframes_seek_overlap_hold_and_restore_independently() {
        use editor_core::keyframes::{KeyframeClip, Property};
        let mut doc = ProjectDocument::default();
        let mut zoom = KeyframeClip::new(Property::CameraZoom);
        zoom.keys[1].value = 2.0;
        let mut later = zoom.clone();
        later.duration = 1.0;
        later.keys[1].time = 1.0;
        later.keys[1].value = 3.0;
        let mut vignette = KeyframeClip::new(Property::Vignette);
        vignette.hold = true;
        doc.events = vec![
            ChartEvent::new(0, zoom.event_name()),
            ChartEvent::new(384, later.event_name()),
            ChartEvent::new(0, vignette.event_name()),
        ];
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let mid = evaluate_game_state(&doc, &timing, 1.5, 1.0);
        assert!(
            (mid.camera_zoom - 2.0).abs() < 0.0001,
            "latest clip wins, zooms must not multiply"
        );
        assert!(mid.vignette_alpha > 0.0);
        let end = evaluate_game_state(&doc, &timing, 5.0, 1.0);
        assert_eq!(end.camera_zoom, 1.0);
        assert_eq!(end.vignette_alpha, 0.6);
        assert_eq!(
            evaluate_game_state(&doc, &timing, 0.0, 1.0).camera_zoom,
            1.0
        );
    }

    #[test]
    fn moved_events_replay_chronologically_when_scrubbing() {
        let doc = ProjectDocument {
            events: vec![
                ChartEvent::new(768, "bg.rain.stop"),
                ChartEvent::new(384, "bg.color=#00ff00"),
                ChartEvent::new(192, "bg.color=#ff0000"),
                ChartEvent::new(0, "bg.rain.start"),
            ],
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);

        let after_color_change = evaluate_game_state(&doc, &timing, 1.5, 1.0);
        assert_eq!(after_color_change.bg_color, [0.0, 1.0, 0.0, 1.0]);
        assert!(after_color_change.is_rain_active);

        let before_color_change = evaluate_game_state(&doc, &timing, 0.75, 1.0);
        assert_eq!(before_color_change.bg_color, [1.0, 0.0, 0.0, 1.0]);
        assert!(before_color_change.is_rain_active);
        assert!(!evaluate_game_state(&doc, &timing, 2.5, 1.0).is_rain_active);
    }

    #[test]
    fn malformed_unicode_colors_keep_the_previous_color() {
        let doc = ProjectDocument {
            theme_color: "#💙ab".to_string(),
            elements_color: "#💙abcd".to_string(),
            events: vec![
                ChartEvent::new(0, "bg.color=#ff0000"),
                ChartEvent::new(192, "bg.color=#💙ab"),
                ChartEvent::new(192, "el.color=#💙abcd"),
            ],
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);

        let state = evaluate_game_state(&doc, &timing, 1.0, 1.0);
        assert_eq!(state.bg_color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(state.el_color, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn supported_lanes_and_open_notes_match_unity_parser() {
        let mut doc = ProjectDocument::default();
        doc.tracks[0].notes = vec![
            Note::new_tap(192, 4),
            Note::new_tap(192, 5),
            Note::new_tap(192, 7),
            Note::new_tap(192, 99),
        ];
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let state = evaluate_game_state(&doc, &timing, 0.0, 1.0);

        let lanes: Vec<_> = state
            .approaching_notes
            .iter()
            .map(|note| note.lane)
            .collect();
        assert_eq!(lanes, vec![4, 0]);
    }

    #[test]
    fn hold_crossing_bpm_change_keeps_unity_initial_bpm_duration() {
        let mut doc = ProjectDocument {
            bpm_changes: vec![
                BpmChange {
                    tick: 0,
                    bpm: 120.0,
                },
                BpmChange {
                    tick: 192,
                    bpm: 240.0,
                },
            ],
            ..Default::default()
        };
        doc.tracks[0].notes = vec![Note::new_hold(0, 2, 384)];
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let state = evaluate_game_state(&doc, &timing, 0.9, 1.0);

        assert_eq!(state.approaching_notes.len(), 1);
        let hold = &state.approaching_notes[0];
        assert_eq!(hold.length_seconds, 1.0);
        assert!(hold.is_active_hold);
        assert_eq!(timing.hold_duration_exact(0, 384), 0.75);
    }

    #[test]
    fn test_complex_flash_color_blend() {
        let doc = ProjectDocument {
            events: vec![ChartEvent::new(
                0,
                "bg.flash(color=#FF0000,color2=#00FF00,dur=1.0,alpha=1.0)",
            )],
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);

        // At t = 0.05, flash is active, close to red
        let state_start = evaluate_game_state(&doc, &timing, 0.05, 1.0);
        assert!(state_start.flash_alpha > 0.5);
        assert!(state_start.flash_color[0] > 0.8); // Mostly Red

        // At t = 0.5, flash has blended halfway to green
        let state_mid = evaluate_game_state(&doc, &timing, 0.5, 1.0);
        assert!(state_mid.flash_alpha > 0.1);
        assert!(state_mid.flash_color[1] > 0.3); // Green component risen

        // At t = 1.1, flash is completed
        let state_end = evaluate_game_state(&doc, &timing, 1.1, 1.0);
        assert_eq!(state_end.flash_alpha, 0.0);
    }

    #[test]
    fn test_complex_shake_evaluation() {
        let doc = ProjectDocument {
            events: vec![ChartEvent::new(0, "bg.shake(intensity=2.0,dur=0.5,axis=x)")],
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);

        // At t = 0.1, horizontal shake is active, Y is zero
        let state = evaluate_game_state(&doc, &timing, 0.1, 1.0);
        assert_ne!(state.shake_offset.0, 0.0);
        assert_eq!(state.shake_offset.1, 0.0);

        // At t = 0.6, shake has ended
        let state_end = evaluate_game_state(&doc, &timing, 0.6, 1.0);
        assert_eq!(state_end.shake_offset, (0.0, 0.0));
    }

    #[test]
    fn unity_1_to_1_scale_parity_for_camera_and_element_effects() {
        let doc = ProjectDocument {
            events: vec![
                ChartEvent::new(0, "bg.flash"),
                ChartEvent::new(0, "bg.zoom"),
                ChartEvent::new(0, "el.pulse"),
                ChartEvent::new(0, "el.spin"),
                ChartEvent::new(0, "el.flash"),
                ChartEvent::new(0, "el.shake"),
            ],
            ..Default::default()
        };
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);

        // At t = 0.0: flash_alpha is exact 0.95 (no 0.7 damping), el_flash is 1.0
        let s0 = evaluate_game_state(&doc, &timing, 0.0, 1.0);
        assert!((s0.flash_alpha - 0.95).abs() < 1e-4);
        assert!((s0.el_flash - 1.0).abs() < 1e-4);
        // el.shake must not pollute camera shake_offset
        assert_eq!(s0.shake_offset, (0.0, 0.0));
        assert!(s0.el_shake_offset.0.abs() <= 0.08 && s0.el_shake_offset.1.abs() <= 0.08);

        // At t = 0.1 (midpoint of el.pulse 0.2s): el_scale reaches peak 1.3
        let s_pulse_peak = evaluate_game_state(&doc, &timing, 0.1, 1.0);
        assert!((s_pulse_peak.el_scale - 1.3).abs() < 1e-4);

        // At t = 0.125 (midpoint of bg.zoom 0.25s and el.spin 0.25s):
        // camera_ortho_size reaches 2.0 - 0.5 = 1.5, el_rotation_deg reaches 30.0
        let s_zoom_peak = evaluate_game_state(&doc, &timing, 0.125, 1.0);
        assert!((s_zoom_peak.camera_ortho_size - 1.5).abs() < 1e-4);
        assert!((s_zoom_peak.camera_zoom - (2.0 / 1.5)).abs() < 1e-4);
        assert!((s_zoom_peak.el_rotation_deg - 30.0).abs() < 1e-4);
    }
}
