//! Contextual controls edit the draft only; Apply remains one undoable operation.
use super::*;
use editor_core::effect_settings::EffectSettings;

fn number(ui: &mut Ui, label: &str, value: &mut f32, min: f32, max: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(min..=max).speed(0.02));
    });
}
fn integer(ui: &mut Ui, label: &str, value: &mut i32, min: i32, max: i32) {
    ui.horizontal_wrapped(|ui| { ui.label(label); ui.add(egui::DragValue::new(value).range(min..=max)); });
}
fn choice(ui: &mut Ui, label: &str, value: &mut String, choices: &[(&str, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        let selected = choices.iter().find(|(id, _)| *id == value).map_or(value.as_str(), |(_, label)| *label);
        egui::ComboBox::from_id_salt(label).selected_text(selected).show_ui(ui, |ui| {
            for (id, label) in choices { ui.selectable_value(value, (*id).into(), *label); }
        });
    });
}
fn color(ui: &mut Ui, label: &str, value: &mut String) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        let mut rgb = parse_color(value).unwrap_or([255; 3]);
        if ui.color_edit_button_srgb(&mut rgb).changed() { *value = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]); }
        ui.monospace(value.as_str());
    });
}
fn tint(ui: &mut Ui, settings: &mut EffectSettings, default: &str) {
    if ui.checkbox(&mut settings.use_color, "Color personalizado").changed() && settings.use_color { settings.color = default.into(); }
    if settings.use_color { color(ui, "Color", &mut settings.color); }
}
const AXES: &[(&str, &str)] = &[("xy", "Ambos"), ("x", "Horizontal"), ("y", "Vertical")];
const NOISE: &[(&str, &str)] = &[("static", "Estática TV"), ("grain", "Grano"), ("scanlines", "Líneas de escaneo"), ("glitch", "Interferencia"), ("combined", "Combinado"), ("film", "Grano de película")];
const BLENDS: &[(&str, &str)] = &[("mix", "Mezclar"), ("bands", "Bandas"), ("alternate", "Alternar"), ("pulse", "Pulsar")];
const DECAYS: &[(&str, &str)] = &[("smooth", "Suave"), ("linear", "Lineal"), ("exp", "Exponencial"), ("none", "Constante")];

pub(super) fn show(ui: &mut Ui, clip: &mut KeyframeClip) {
    let target = clip.target;
    if matches!(target, Property::BackgroundColor | Property::ElementsColor | Property::ElementsOpacity | Property::ParticlesOpacity | Property::ElementsDistortion | Property::BackgroundDistortion | Property::ParticlesEmission) { return; }
    let before = clip.settings.clone().unwrap_or_default();
    let mut s = before.clone();
    ui.separator();
    ui.strong("Personalización");
    ui.push_id("effect_customization", |ui| {
        match target {
            Property::Noise => {
                choice(ui, "Modo de ruido", &mut s.noise_mode, NOISE);
                if s.noise_mode == "film" {
                    // Same stored fields, reinterpreted by Unity's per-pixel film grain pass.
                    number(ui, "Aspereza", &mut s.noise_density, 0.05, 1.0);
                    number(ui, "Tamaño del grano", &mut s.noise_scale, 0.25, 4.0);
                    number(ui, "Cambios por segundo", &mut s.noise_speed, 0.0, 60.0);
                    number(ui, "Ruido de color", &mut s.noise_bands, 0.0, 1.0);
                    tint(ui, &mut s, "#FFFFFF");
                    ui.small("El grano real se ve en la vista previa nativa; el lienzo muestra una aproximación.");
                } else {
                    number(ui, "Densidad", &mut s.noise_density, 0.05, 1.0);
                    number(ui, "Escala del grano", &mut s.noise_scale, 0.25, 4.0);
                    number(ui, "Velocidad del ruido", &mut s.noise_speed, 0.0, 60.0);
                    number(ui, "Bandas TV", &mut s.noise_bands, 0.0, 1.0);
                    tint(ui, &mut s, "#FFFFFF");
                    ui.checkbox(&mut s.color2_enabled, "Segundo color");
                    if s.color2_enabled { color(ui, "Color secundario", &mut s.color2); choice(ui, "Mezcla de colores", &mut s.noise_blend, BLENDS); }
                }
                integer(ui, "Semilla", &mut s.seed, 0, 1_000_000);
            }
            Property::Vignette => { number(ui, "Suavidad del borde", &mut s.vignette_softness, 0.1, 1.0); tint(ui, &mut s, "#000000"); }
            Property::Blur => {
                number(ui, "Radio del desenfoque", &mut s.blur_radius, 1.0, 40.0);
                let mut axis = match clip.axis { ShakeAxis::X => "x", ShakeAxis::Y => "y", _ => "xy" }.to_owned();
                choice(ui, "Dirección del desenfoque", &mut axis, AXES);
                clip.axis = match axis.as_str() { "x" => ShakeAxis::X, "y" => ShakeAxis::Y, _ => ShakeAxis::Xy };
            }
            Property::Pixelate => { number(ui, "Tamaño máximo del píxel", &mut s.pixel_size, 2.0, 160.0); number(ui, "Proporción del píxel", &mut s.pixel_aspect, 0.2, 5.0); }
            Property::Letterbox => {
                number(ui, "Tamaño máximo de barras", &mut s.bar_size, 0.01, 0.45);
                choice(ui, "Ubicación de barras", &mut s.bar_mode, &[("horizontal", "Arriba y abajo"), ("vertical", "Izquierda y derecha"), ("both", "Cuatro lados")]);
                tint(ui, &mut s, "#000000");
            }
            Property::Fisheye => {
                number(ui, "Curvatura de lente", &mut s.fisheye_strength, 0.1, 4.0);
                number(ui, "Zoom de lente", &mut s.fisheye_zoom, 0.25, 3.0);
                center(ui, &mut s);
                choice(ui, "Fuera de la imagen", &mut s.fisheye_edges, &[("black", "Negro"), ("clamp", "Extender bordes")]);
            }
            Property::Glitch => {
                number(ui, "Velocidad de interferencia", &mut s.glitch_speed, 0.0, 60.0);
                number(ui, "Número de bandas", &mut s.glitch_bands, 1.0, 128.0);
                number(ui, "Desplazamiento horizontal", &mut s.glitch_displacement, 0.0, 0.5);
                number(ui, "Separación RGB", &mut s.glitch_rgb, 0.0, 0.1);
                number(ui, "Líneas de escaneo", &mut s.glitch_scanlines, 0.0, 1.0);
                integer(ui, "Semilla", &mut s.seed, 0, 1_000_000);
            }
            Property::Glow => {
                number(ui, "Radio del resplandor", &mut s.glow_radius, 1.0, 30.0);
                number(ui, "Umbral de brillo", &mut s.glow_threshold, 0.0, 1.0);
                number(ui, "Ganancia de brillo", &mut s.glow_gain, 0.0, 8.0);
                tint(ui, &mut s, "#FFFFFF");
            }
            Property::Blackout => tint(ui, &mut s, "#000000"),
            Property::AudioSpectrum => {
                ui.small("Visible en Previsualización de Unity con audio cargado.");
                integer(ui, "Bandas de frecuencia", &mut s.spectrum_bands, 8, 64);
                number(ui, "Sensibilidad", &mut s.spectrum_gain, 0.25, 12.0);
                number(ui, "Altura", &mut s.spectrum_height, 0.04, 0.4);
                ui.checkbox(&mut s.spectrum_mirror, "Barras en espejo");
                tint(ui, &mut s, "#40DFFF");
            }
            Property::CameraZoom | Property::CameraRotation => center(ui, &mut s),
            Property::CameraBop => {
                ui.checkbox(&mut s.r#repeat, "Repetir al ritmo");
                if s.r#repeat { integer(ui, "Intervalo de beats", &mut s.bop_interval, 1, 16); }
                number(ui, "Recuperación del rebote", &mut s.bop_decay, 1.0, 30.0);
                number(ui, "Rebote del HUD", &mut s.bop_hud, 0.0, 0.3);
            }
            Property::ElementsPulse | Property::ElementsSpin | Property::ElementsFlash => {
                ui.checkbox(&mut s.r#repeat, "Repetir movimiento");
                if s.r#repeat { number(ui, "Repeticiones por segundo", &mut clip.speed, 0.0, 10.0); }
                if target != Property::ElementsFlash { choice(ui, "Forma del movimiento", &mut s.wave, &[("triangle", "Ida y vuelta"), ("sine", "Senoidal"), ("square", "Por pasos")]); }
                if target == Property::ElementsFlash { tint(ui, &mut s, "#FFFFFF"); }
            }
            Property::CameraShake | Property::ElementsShake => {
                if target == Property::ElementsShake {
                    number(ui, "Frecuencia del temblor", &mut clip.frequency, 0.1, 60.0);
                    let mut axis = match clip.axis { ShakeAxis::X => "x", ShakeAxis::Y => "y", _ => "xy" }.to_owned();
                    choice(ui, "Ejes de temblor", &mut axis, AXES);
                    clip.axis = match axis.as_str() { "x" => ShakeAxis::X, "y" => ShakeAxis::Y, _ => ShakeAxis::Xy };
                }
                integer(ui, "Semilla", &mut s.seed, 0, 1_000_000);
            }
            Property::ParticlesStyle | Property::ParticlesBurst | Property::Rain => {
                if target == Property::ParticlesStyle { number(ui, "Cantidad de partículas", &mut s.particle_rate, 0.0, 5.0); }
                number(ui, "Tamaño de partículas", &mut s.particle_size, 0.1, 5.0);
                number(ui, "Velocidad de partículas", &mut s.particle_speed, 0.0, 5.0);
                number(ui, "Vida de partículas", &mut s.particle_lifetime, 0.1, 5.0);
                number(ui, "Ángulo de movimiento", &mut s.particle_angle, -180.0, 180.0);
                number(ui, "Dispersión", &mut s.particle_spread, 0.1, 3.0);
                if target == Property::ParticlesStyle { number(ui, "Turbulencia", &mut s.particle_turbulence, 0.0, 3.0); number(ui, "Reacción a la música", &mut s.particle_audio, 0.0, 2.0); }
                if target == Property::ParticlesStyle { choice(ui, "Forma de partícula", &mut s.particle_shape, &[("preset", "Original del ambiente"), ("diamond", "Rombo"), ("star", "Estrella"), ("circle", "Círculo")]); }
                if target == Property::ParticlesBurst {
                    choice(ui, "Forma de la ráfaga", &mut s.particle_shape, &[("preset", "Resplandor"), ("spark", "Chispa"), ("ring", "Anillo")]);
                    center(ui, &mut s);
                }
                tint(ui, &mut s, "#FFFFFF");
                integer(ui, "Semilla", &mut s.seed, 0, 1_000_000);
            }
            _ => {}
        }
    });
    if s != before { clip.settings = Some(s); }
    if clip.settings.is_some() && ui.button("Restablecer personalización").clicked() { clip.settings = None; }
}
fn center(ui: &mut Ui, s: &mut EffectSettings) {
    number(ui, "Centro horizontal", &mut s.center_x, 0.0, 1.0);
    number(ui, "Centro vertical", &mut s.center_y, 0.0, 1.0);
}
fn optional_number(ui: &mut Ui, label: &str, value: &mut Option<f32>, default: f32, min: f32, max: f32) {
    let mut local = value.unwrap_or(default); let before = local;
    number(ui, label, &mut local, min, max); if local != before { *value = Some(local); }
}
fn optional_choice(ui: &mut Ui, label: &str, value: &mut Option<String>, default: &str, choices: &[(&str, &str)]) {
    let mut local = value.clone().unwrap_or_else(|| default.into()); let before = local.clone();
    choice(ui, label, &mut local, choices); if local != before { *value = Some(local); }
}
fn optional_color(ui: &mut Ui, label: &str, value: &mut Option<String>, default: &str) {
    let mut local = value.clone().unwrap_or_else(|| default.into()); let before = local.clone();
    color(ui, label, &mut local); if local != before { *value = Some(local); }
}
pub(super) fn legacy(ui: &mut Ui, name: &mut String) {
    let mut category = parse_event_string(name);
    if matches!(category, EffectCategory::Background(BgEffect::Strobe)) {
        *name = FlashConfig { mode:Some("strobe".into()), duration:Some(0.24), ..Default::default() }.format_event();
        legacy(ui,name);
        return;
    }
    let before = category.clone();
    let continuous=matches!(category,EffectCategory::Background(BgEffect::VignetteStart(_) | BgEffect::NoiseStart(_)));
    ui.push_id("legacy_properties", |ui| match &mut category {
        EffectCategory::Background(BgEffect::Flash(c)) => {
            optional_number(ui, "Opacidad máxima", &mut c.alpha, 0.95, 0.0, 1.0);
            optional_color(ui, "Color del flash", &mut c.color, "#FFFFFF");
            let mut second = c.color2.is_some();
            if ui.checkbox(&mut second, "Segundo color").changed() { c.color2 = second.then(|| "#00D2FF".into()); }
            if second { optional_color(ui, "Color secundario", &mut c.color2, "#00D2FF"); }
            let mut third = c.color3.is_some();
            if ui.checkbox(&mut third, "Tercer color").changed() { c.color3 = third.then(|| "#FF4D9D".into()); }
            if third { optional_color(ui, "Tercer color del flash", &mut c.color3, "#FF4D9D"); }
            optional_choice(ui, "Patrón del flash", &mut c.mode, "fade", &[("fade","Fundido"),("wave","Onda"),("strobe","Estrobo"),("black","Oscuro"),("tricolor","Tres colores"),("gradient_v","Gradiente vertical"),("gradient_h","Gradiente horizontal"),("radial","Radial"),("split","Dividido"),("diagonal","Diagonal"),("bars","Barras"),("prism","Prisma")]);
            optional_number(ui, "Frecuencia del flash", &mut c.speed, 20.0, 1.0, 60.0);
            optional_choice(ui, "Caída del flash", &mut c.decay, "smooth", &[("smooth","Suave"),("linear","Lineal"),("exp","Exponencial"),("double","Doble"),("triple","Triple"),("swell","Creciente")]);
        }
        EffectCategory::Background(BgEffect::Shake(c)) => {
            optional_number(ui, "Intensidad del temblor", &mut c.intensity, 1.0, 0.0, 8.0);
            optional_number(ui, "Frecuencia", &mut c.frequency, 30.0, 1.0, 60.0);
            optional_choice(ui, "Ejes", &mut c.axis, "xy", &[("xy","Ambos"),("x","Horizontal"),("y","Vertical"),("rot","Rotación"),("all","Todos")]);
            optional_choice(ui, "Caída", &mut c.decay, "linear", DECAYS);
        }
        EffectCategory::Background(BgEffect::Vignette(c) | BgEffect::VignetteStart(c)) => {
            optional_number(ui, "Opacidad", &mut c.intensity, 0.85, 0.0, 1.0);
            optional_color(ui, "Color", &mut c.color, "#000000");
            optional_number(ui, "Suavidad del borde", &mut c.smoothness, 0.5, 0.1, 1.0);
            if !continuous { optional_choice(ui, "Caída", &mut c.decay, "smooth", DECAYS); }
        }
        EffectCategory::Background(BgEffect::Noise(c) | BgEffect::NoiseStart(c)) => {
            optional_number(ui, "Opacidad", &mut c.intensity, 0.35, 0.0, 1.0);
            optional_choice(ui, "Modo de ruido", &mut c.mode, "static", NOISE);
            optional_number(ui, "Densidad", &mut c.density, 0.45, 0.05, 1.0);
            optional_number(ui, "Escala del grano", &mut c.scale, 1.0, 0.25, 4.0);
            optional_number(ui, "Velocidad del ruido", &mut c.speed, 24.0, 0.0, 60.0);
            optional_number(ui, "Bandas TV", &mut c.bands, 0.4, 0.0, 1.0);
            optional_color(ui, "Color del ruido", &mut c.color, "#FFFFFF");
            let mut second = c.color2.is_some();
            if ui.checkbox(&mut second, "Segundo color").changed() { c.color2 = second.then(|| "#00D2FF".into()); }
            if second { optional_color(ui, "Color secundario", &mut c.color2, "#00D2FF"); optional_choice(ui, "Mezcla", &mut c.blend, "mix", BLENDS); }
            if !continuous { optional_choice(ui, "Caída", &mut c.decay, "smooth", DECAYS); }
        }
        EffectCategory::Background(BgEffect::BopInterval { interval }) => integer(ui, "Intervalo de beats", interval, 1, 16),
        EffectCategory::Background(BgEffect::BopStop | BgEffect::RainStop | BgEffect::ParticlesStop | BgEffect::VignetteStop | BgEffect::NoiseStop) => { ui.label("Detiene el efecto correspondiente en este instante. Edita su bloque de inicio para personalizarlo."); }
        EffectCategory::Section(section) => { ui.label("Nombre de sección"); ui.text_edit_singleline(section); }
        _ => { ui.label("Evento personalizado"); ui.add(egui::TextEdit::multiline(name).desired_rows(3).desired_width(f32::INFINITY)); }
    });
    if category != before { *name = format_event_string(&category); }
}

pub(super) fn editable(name: &str) -> Option<KeyframeClip> {
    if let Some(clip) = KeyframeClip::parse(name) { return Some(clip); }
    let color = match parse_event_string(name) {
        EffectCategory::Background(BgEffect::Color {hex}) | EffectCategory::Legacy(LegacyEffect::ThemeColor {hex}) => Some((Property::BackgroundColor,hex)),
        EffectCategory::Element(ElEffect::Color {hex}) | EffectCategory::Legacy(LegacyEffect::ElementsColor {hex}) => Some((Property::ElementsColor,hex)),
        _ => None
    };
    if let Some((target,color))=color {
        parse_color(&color)?;
        let mut clip=KeyframeClip::new(target);clip.keys.truncate(1);clip.keys[0].color=color;clip.hold=true;return Some(clip);
    }
    let (property, value, duration, repeat) = match parse_event_string(name) {
        EffectCategory::Element(ElEffect::Pulse) => (Property::ElementsPulse, 0.3, 0.25, false),
        EffectCategory::Legacy(LegacyEffect::Pulse) => (Property::ElementsPulse, 0.3, 0.25, false),
        EffectCategory::Element(ElEffect::Spin) => (Property::ElementsSpin, 30.0, 0.35, false),
        EffectCategory::Element(ElEffect::Flash) => (Property::ElementsFlash, 1.0, 0.15, false),
        EffectCategory::Element(ElEffect::Shake) => (Property::ElementsShake, 0.1, 0.2, false),
        EffectCategory::Background(BgEffect::Bop { multiplier }) => (Property::CameraBop, multiplier.unwrap_or(1.0), 0.8, false),
        EffectCategory::Background(BgEffect::BopStart { multiplier }) => (Property::CameraBop, multiplier.unwrap_or(1.0), 4.0, true),
        EffectCategory::Background(BgEffect::RainStart) => (Property::Rain, 50.0, 4.0, false),
        EffectCategory::Background(BgEffect::ParticlesBurst) => (Property::ParticlesBurst, 65.0, 2.0, false),
        EffectCategory::Background(BgEffect::ParticlesStart) => (Property::ParticlesEmission, 1.0, 4.0, false),
        EffectCategory::Background(BgEffect::Zoom) => (Property::CameraZoom, 1.25, 0.25, false),
        _ => return None,
    };
    let mut clip = KeyframeClip::new(property);
    clip.resize(duration);
    clip.keys.truncate(1);
    clip.keys[0].value = value;
    if repeat { clip.settings = Some(EffectSettings { r#repeat: true, ..Default::default() }); }
    Some(clip)
}
