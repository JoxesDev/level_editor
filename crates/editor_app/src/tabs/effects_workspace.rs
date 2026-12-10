//! Effects workspace: one catalog, one contextual inspector and an editable timeline.
use super::*;
use editor_core::keyframes::{
    parse_color, Easing, ElementTarget, Keyframe, KeyframeClip, Property, ShakeAxis,
};
#[path = "effect_options_ui.rs"]
mod options_ui;

const DEFAULT_FLASH_DURATION: f32 = 0.3;

#[derive(Clone, Debug)]
struct Span {
    event: ChartEvent,
    stop: Option<ChartEvent>,
    start: f32,
    duration: Option<f32>,
}

fn stop_name(name: &str) -> Option<&'static str> {
    let name = name
        .strip_prefix("cam.")
        .map(|s| format!("bg.{s}"))
        .unwrap_or_else(|| name.to_owned());
    if name.starts_with("bg.vignette.start") {
        Some("bg.vignette.stop")
    } else if ["bg.noise.start", "bg.grain.start", "bg.static.start"]
        .iter()
        .any(|s| name.starts_with(s))
    {
        Some("bg.noise.stop")
    } else if name.starts_with("bg.bop.start") || name.starts_with("fnf.start") {
        Some("bg.bop.stop")
    } else if name == "bg.rain.start" {
        Some("bg.rain.stop")
    } else if name == "bg.particles.start" {
        Some("bg.particles.stop")
    } else {
        None
    }
}
fn canonical_stop(name: &str) -> &str {
    match name {
        "cam.vignette.stop" => "bg.vignette.stop",
        "cam.noise.stop" | "bg.grain.stop" | "bg.static.stop" => "bg.noise.stop",
        "cam.bop.stop" | "fnf.stop" => "bg.bop.stop",
        _ => name,
    }
}
fn span(state: &AppState, event: &ChartEvent) -> Span {
    let start = state.timing.tick_to_seconds(event.tick);
    let stop = stop_name(&event.event_name).and_then(|stop| {
        state
            .document
            .events
            .iter()
            .filter(|e| e.tick > event.tick && canonical_stop(&e.event_name) == stop)
            .min_by_key(|e| e.tick)
            .cloned()
    });
    let duration = if let Some(clip) = KeyframeClip::parse(&event.event_name) {
        Some(clip.duration)
    } else if stop_name(&event.event_name).is_some() {
        Some(
            stop.as_ref()
                .map(|e| state.timing.tick_to_seconds(e.tick) - start)
                .unwrap_or_else(|| level_end(state).max(start + 4.0) - start),
        )
    } else {
        match parse_event_string(&event.event_name) {
            EffectCategory::Background(BgEffect::Flash(c)) => {
                Some(c.duration.unwrap_or(DEFAULT_FLASH_DURATION))
            }
            EffectCategory::Background(BgEffect::Shake(c)) => Some(c.duration.unwrap_or(0.35)),
            EffectCategory::Background(BgEffect::Vignette(c)) => Some(c.duration.unwrap_or(0.55)),
            EffectCategory::Background(BgEffect::Noise(c)) => Some(c.duration.unwrap_or(0.45)),
            EffectCategory::Background(BgEffect::Strobe) => Some(0.24),
            _ => options_ui::editable(&event.event_name).map(|c| c.duration),
        }
    };
    Span {
        event: event.clone(),
        stop,
        start,
        duration,
    }
}
fn level_end(state: &AppState) -> f32 {
    let max = state
        .document
        .events
        .iter()
        .map(|e| {
            state.timing.tick_to_seconds(e.tick)
                + KeyframeClip::parse(&e.event_name).map_or(0.0, |c| c.duration)
        })
        .fold(0.0_f32, f32::max);
    let note_end = state
        .document
        .tracks
        .iter()
        .flat_map(|t| &t.notes)
        .map(|n| state.timing.tick_to_seconds(n.end_tick()))
        .fold(0.0_f32, f32::max);
    state.audio.duration_seconds.max(max).max(note_end).max(8.0)
}
fn timed_name(name: &str, duration: f32) -> String {
    if let Some(mut clip) = KeyframeClip::parse(name) {
        clip.resize(duration);
        return clip.event_name();
    }
    match parse_event_string(name) {
        EffectCategory::Background(BgEffect::Flash(mut c)) => {
            c.duration = Some(duration);
            c.format_event()
        }
        EffectCategory::Background(BgEffect::Shake(mut c)) => {
            c.duration = Some(duration);
            c.format_event()
        }
        EffectCategory::Background(BgEffect::Vignette(mut c)) => {
            c.duration = Some(duration);
            c.format_event_with_prefix("bg.vignette")
        }
        EffectCategory::Background(BgEffect::Noise(mut c)) => {
            c.duration = Some(duration);
            c.format_event_with_prefix("bg.noise")
        }
        _ => name.to_owned(),
    }
}
fn modify(old: &ChartEvent, tick: i64, name: String) -> Option<Command> {
    (old.tick != tick || old.event_name != name).then(|| Command::ModifyEvent {
        id: old.id,
        old_tick: old.tick,
        old_name: old.event_name.clone(),
        new_tick: tick,
        new_name: name,
    })
}
fn edit_span(state: &mut AppState, old: &Span, start: f32, duration: Option<f32>, name: &str) {
    let tick = state.timing.seconds_to_tick(start.max(0.0)).max(0);
    let start = state.timing.tick_to_seconds(tick);
    let mut commands = Vec::new();
    let name = duration
        .filter(|_| old.duration.is_some())
        .map_or_else(|| name.to_owned(), |d| timed_name(name, d.max(0.01)));
    if let Some(cmd) = modify(&old.event, tick, name) {
        commands.push(cmd);
    }
    if let Some(d) = duration {
        let end = state
            .timing
            .seconds_to_tick(start + d.max(0.01))
            .max(tick + 1);
        if let Some(stop) = &old.stop {
            if let Some(cmd) = modify(stop, end, stop.event_name.clone()) {
                commands.push(cmd);
            }
        } else if let Some(stop) = stop_name(&old.event.event_name) {
            commands.push(Command::AddEvents {
                events: vec![ChartEvent::new(end, stop)],
            });
        }
    }
    if !commands.is_empty() {
        state
            .history
            .execute(Command::Batch(commands), &mut state.document);
    }
}

#[derive(Clone, Copy)]
enum CatalogEffect {
    Property(Property),
    ParticleStyle(u8),
    TexturedBurst(&'static str),
    FilmGrain,
    CameraMotion(Property, &'static [(f32, f32)]),
    Event(&'static str),
}
struct CatalogGroup {
    label: &'static str,
    effects: &'static [(&'static str, CatalogEffect)],
}
const CATALOG: &[CatalogGroup] = &[
    CatalogGroup {
        label: "Cámara",
        effects: &[
            ("Impacto de cámara", CatalogEffect::CameraMotion(Property::CameraZoom, &[(0.0, 1.16), (0.32, 1.0)])),
            ("Barrido de cámara", CatalogEffect::CameraMotion(Property::CameraRotation, &[(0.0, 0.0), (0.14, 6.0), (0.50, 0.0)])),
            ("Pulso de temblor", CatalogEffect::Event("bg.shake")),
            (
                "Shake continuo",
                CatalogEffect::Property(Property::CameraShake),
            ),
            (
                "Zoom de cámara",
                CatalogEffect::Property(Property::CameraZoom),
            ),
            ("Rebote de cámara", CatalogEffect::Property(Property::CameraBop)),
            (
                "Rotación de cámara",
                CatalogEffect::Property(Property::CameraRotation),
            ),
        ],
    },
    CatalogGroup {
        label: "Colores",
        effects: &[
            (
                "Color del fondo",
                CatalogEffect::Property(Property::BackgroundColor),
            ),
            (
                "Color de elementos",
                CatalogEffect::Property(Property::ElementsColor),
            ),
        ],
    },
    CatalogGroup {
        label: "Pantalla",
        effects: &[
            ("Flash", CatalogEffect::Event("bg.flash")),
            ("Viñeta", CatalogEffect::Property(Property::Vignette)),
            ("Ruido", CatalogEffect::Property(Property::Noise)),
            ("Grano de película", CatalogEffect::FilmGrain),
            ("Blackout", CatalogEffect::Property(Property::Blackout)),
            ("Desenfoque", CatalogEffect::Property(Property::Blur)),
            ("Desenfoque por píxel", CatalogEffect::Property(Property::Pixelate)),
            ("Barras cinematográficas", CatalogEffect::Property(Property::Letterbox)),
            ("Ojo de pez", CatalogEffect::Property(Property::Fisheye)),
            ("Glitch", CatalogEffect::Property(Property::Glitch)),
            ("Glow", CatalogEffect::Property(Property::Glow)),
        ],
    },
    CatalogGroup {
        label: "Elementos",
        effects: &[
            ("Pulso de elementos", CatalogEffect::Property(Property::ElementsPulse)),
            ("Giro de elementos", CatalogEffect::Property(Property::ElementsSpin)),
            ("Flash de elementos", CatalogEffect::Property(Property::ElementsFlash)),
            ("Temblor de elementos", CatalogEffect::Property(Property::ElementsShake)),
            (
                "Opacidad de elementos",
                CatalogEffect::Property(Property::ElementsOpacity),
            ),
            (
                "Distorsión de elementos",
                CatalogEffect::Property(Property::ElementsDistortion),
            ),
        ],
    },
    CatalogGroup {
        label: "Ambiente",
        effects: &[
            ("Partículas", CatalogEffect::Property(Property::ParticlesBurst)),
            ("Ráfaga de chispas", CatalogEffect::TexturedBurst("spark")),
            ("Anillo de impacto", CatalogEffect::TexturedBurst("ring")),
            ("Espectro de audio", CatalogEffect::Property(Property::AudioSpectrum)),
            ("Lluvia", CatalogEffect::Property(Property::Rain)),
            ("Emisión de partículas", CatalogEffect::Property(Property::ParticlesEmission)),
            ("Nieve", CatalogEffect::ParticleStyle(0)),
            ("Lluvia reactiva", CatalogEffect::ParticleStyle(1)),
            ("Cielo estrellado", CatalogEffect::ParticleStyle(2)),
            ("Tormenta", CatalogEffect::ParticleStyle(3)),
            ("Viento", CatalogEffect::ParticleStyle(4)),
            ("Opacidad de partículas", CatalogEffect::Property(Property::ParticlesOpacity)),
            (
                "Distorsión del fondo",
                CatalogEffect::Property(Property::BackgroundDistortion),
            ),
        ],
    },
];

/// A catalog effect starts with one fixed value. Animation is enabled in Properties.
fn fixed_effect(state: &AppState, target: Property) -> KeyframeClip {
    let mut clip = KeyframeClip::new(target);
    clip.keys.truncate(1);
    clip.keys[0].value = match target {
        Property::CameraZoom => 1.25,
        Property::CameraRotation => 15.0,
        Property::Vignette => 0.6,
        Property::Noise => 0.3,
        Property::ElementsOpacity => 0.5,
        Property::CameraShake => 0.2,
        Property::ElementsDistortion | Property::BackgroundDistortion => 0.4,
        Property::Blackout => 1.0,
        Property::Blur | Property::Pixelate | Property::Fisheye | Property::Glitch => 0.35,
        Property::Glow | Property::Letterbox => 0.5,
        Property::ParticlesStyle => 2.0,
        Property::ParticlesOpacity => 0.5,
        Property::CameraBop | Property::ElementsFlash | Property::ParticlesEmission => 1.0,
        Property::ElementsPulse => 0.3,
        Property::ElementsSpin => 30.0,
        Property::ElementsShake => 0.1,
        Property::Rain => 50.0,
        Property::ParticlesBurst => 65.0,
        Property::AudioSpectrum => 0.85,
        _ => 0.0,
    };
    if target.is_color() {
        let color = if target == Property::BackgroundColor {
            &state.document.theme_color
        } else {
            &state.document.elements_color
        };
        if parse_color(color).is_some() {
            clip.keys[0].color = color.clone();
        }
        clip.hold = true;
    }
    clip
}

fn set_keyframes(clip: &mut KeyframeClip, enabled: bool, local_time: f32) {
    if enabled {
        if clip.keys.len() == 1 {
            clip.keys[0].time = 0.0;
            let mut end = clip.keys[0].clone();
            end.time = clip.duration;
            clip.keys.push(end);
        }
    } else {
        let mut fixed = clip.sample(local_time.clamp(0.0, clip.duration));
        fixed.time = 0.0;
        clip.keys = vec![fixed];
    }
}

pub(super) fn catalog(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        ui.heading("Efectos");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Generador y paleta...").clicked() {
                effects_tools::open(ui.ctx());
            }
        });
    });
    ui.label(
        egui::RichText::new("Añadir en el cursor")
            .small()
            .color(COLOR_TEXT_MUTED),
    );
    let search_id = ui.id().with("search");
    let mut search: String = ui
        .ctx()
        .data_mut(|d| d.get_temp(search_id))
        .unwrap_or_default();
    let search_changed = ui
        .add(
            egui::TextEdit::singleline(&mut search)
                .hint_text("Buscar efecto...")
                .desired_width(f32::INFINITY),
        )
        .changed();
    ui.ctx()
        .data_mut(|d| d.insert_temp(search_id, search.clone()));
    ui.add_space(8.0);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("new_fx_catalog")
        .max_height(ui.available_height().max(0.0))
        .auto_shrink([false, false]);
    if search_changed {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    scroll.show(ui, |ui| {
        let query = search.trim().to_lowercase();
        let searching = !query.is_empty();
        let mut found = false;
        for group in CATALOG {
            let matches: Vec<_> = group
                .effects
                .iter()
                .copied()
                .filter(|(label, _)| {
                    label.to_lowercase().contains(&query)
                        || group.label.to_lowercase().contains(&query)
                })
                .collect();
            if matches.is_empty() {
                continue;
            }
            found = true;
            egui::CollapsingHeader::new(format!("{} ({})", group.label, matches.len()))
                .id_salt(("fx_catalog_group", group.label, searching))
                .default_open(group.label == "Cámara")
                .open(searching.then_some(true))
                .show(ui, |ui| {
                    for (label, effect) in matches {
                        if ui
                            .add_sized([ui.available_width(), 28.0], egui::Button::new(label))
                            .clicked()
                        {
                            let tick = state
                                .snap
                                .snap(
                                    state.timing.seconds_to_tick(state.audio.playhead_seconds),
                                    state.document.resolution,
                                )
                                .max(0);
                            let code = match effect {
                                CatalogEffect::Property(target) => {
                                    fixed_effect(state, target).event_name()
                                }
                                CatalogEffect::Event(code) => code.to_owned(),
                                CatalogEffect::CameraMotion(target, points) => {
                                    let mut clip = fixed_effect(state, target);
                                    clip.duration = points.last().unwrap().0;
                                    clip.keys = points.iter().map(|&(time, value)| Keyframe {
                                        time, value, easing: Easing::Smooth, color: "#FFFFFF".into(),
                                    }).collect();
                                    clip.event_name()
                                }
                                CatalogEffect::TexturedBurst(shape) => {
                                    let mut clip = fixed_effect(state, Property::ParticlesBurst);
                                    let ring = shape == "ring";
                                    clip.duration = if ring { 0.48 } else { 0.65 };
                                    clip.keys[0].value = if ring { 1.0 } else { 24.0 };
                                    clip.settings = Some(editor_core::effect_settings::EffectSettings {
                                        particle_shape: shape.into(),
                                        particle_speed: if ring { 0.0 } else { 0.45 },
                                        particle_size: if ring { 4.0 } else { 0.65 },
                                        particle_spread: if ring { 0.1 } else { 0.7 },
                                        ..Default::default()
                                    });
                                    clip.event_name()
                                }
                                CatalogEffect::FilmGrain => {
                                    let mut clip = fixed_effect(state, Property::Noise);
                                    clip.settings = Some(editor_core::effect_settings::EffectSettings {
                                        noise_mode: "film".into(),
                                        noise_scale: 1.0,
                                        noise_bands: 0.0,
                                        ..Default::default()
                                    });
                                    clip.event_name()
                                }
                                CatalogEffect::ParticleStyle(style) => {
                                    let mut clip = fixed_effect(state, Property::ParticlesStyle);
                                    clip.keys[0].value = style as f32;
                                    clip.keys[0].easing = Easing::Step;
                                    clip.event_name()
                                }
                            };
                            super::add_event(state, tick, &code);
                            if stop_name(&code).is_some() {
                                if let Some(event) = state
                                    .document
                                    .events
                                    .iter()
                                    .find(|e| state.selected_events.contains(&e.id))
                                    .cloned()
                                {
                                    let s = span(state, &event);
                                    edit_span(state, &s, s.start, Some(4.0), &code);
                                }
                            }
                        }
                    }
                });
            ui.add_space(4.0);
        }
        if !found {
            ui.label(
                egui::RichText::new("No se encontraron efectos.")
                    .small()
                    .color(COLOR_TEXT_MUTED),
            );
        }
        ui.add_space(12.0);
        ui.collapsing("Imagen del fondo", |ui| {
            crate::background::render_live_picker(ui, state)
        });
    });
}

#[derive(Clone)]
struct Draft {
    original: ChartEvent,
    start: f32,
    duration: Option<f32>,
    name: String,
    key: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShakeKind {
    Pulse,
    Continuous,
}

impl ShakeKind {
    fn from_name(name: &str) -> Option<Self> {
        if pulse_shake_command(name).is_some() {
            Some(Self::Pulse)
        } else if KeyframeClip::parse(name).is_some_and(|clip| clip.target == Property::CameraShake) {
            Some(Self::Continuous)
        } else {
            None
        }
    }
}

fn pulse_shake_command(name: &str) -> Option<&str> {
    let command = name.trim().split(['(', '=', ':']).next()?.trim_end();
    (command.eq_ignore_ascii_case("bg.shake") || command.eq_ignore_ascii_case("cam.shake"))
        .then_some(command)
}

fn apply_to_all_shakes(state: &mut AppState, draft: &mut Draft, original_duration: Option<f32>) {
    let Some(kind) = ShakeKind::from_name(&draft.original.event_name) else {
        return;
    };
    if ShakeKind::from_name(&draft.name) != Some(kind) {
        return;
    }
    let name = match (kind, draft.duration) {
        (ShakeKind::Pulse, Some(duration)) if draft.duration != original_duration => {
            timed_name(&draft.name, duration)
        }
        _ => draft.name.clone(),
    };
    let pulse_options = pulse_shake_command(&name).map(|command| &name.trim()[command.len()..]);
    let commands: Vec<_> = state
        .document
        .events
        .iter()
        .filter_map(|event| {
            if ShakeKind::from_name(&event.event_name) != Some(kind) {
                return None;
            }
            let event_name = match (pulse_shake_command(&event.event_name), pulse_options) {
                (Some(command), Some(options)) => format!("{command}{options}"),
                _ => name.clone(),
            };
            modify(event, event.tick, event_name)
        })
        .collect();
    let count = commands.len();
    if count == 0 {
        state.set_status("Todos los temblores de este tipo ya tienen estos ajustes.", COLOR_TEXT_MUTED);
        return;
    }

    state.history.execute(Command::Batch(commands), &mut state.document);
    if let Some(saved) = state.document.events.iter().find(|e| e.id == draft.original.id) {
        draft.original = saved.clone();
        draft.name = saved.event_name.clone();
        draft.duration = span(state, saved).duration;
    }
    state.set_status(
        format!("Configuración aplicada a {count} bloques de temblor."),
        COLOR_SUCCESS,
    );
}

fn apply_to_all_flashes(state: &mut AppState, draft: &mut Draft, original_duration: Option<f32>) {
    let name = match draft.duration {
        Some(duration) if draft.duration != original_duration => {
            timed_name(&draft.name, duration.max(0.01))
        }
        _ => draft.name.clone(),
    };
    let EffectCategory::Background(BgEffect::Flash(mut template)) = parse_event_string(&name) else {
        return;
    };
    template.duration = Some(template.duration.unwrap_or(DEFAULT_FLASH_DURATION));
    let commands: Vec<_> = state
        .document
        .events
        .iter()
        .filter_map(|event| {
            let EffectCategory::Background(BgEffect::Flash(mut current)) =
                parse_event_string(&event.event_name)
            else {
                return None;
            };
            current.duration = Some(current.duration.unwrap_or(DEFAULT_FLASH_DURATION));
            if current == template {
                return None;
            }
            modify(event, event.tick, name.clone())
        })
        .collect();
    if commands.is_empty() {
        state.set_status("Los flashes ya tienen estas propiedades.", COLOR_TEXT_MUTED);
        return;
    }
    state.history.execute(Command::Batch(commands), &mut state.document);
    if let Some(saved) = state.document.events.iter().find(|e| e.id == draft.original.id) {
        draft.original = saved.clone();
        draft.name = saved.event_name.clone();
        draft.duration = template.duration;
    }
    state.set_status("Configuración aplicada a todos los flashes.", COLOR_SUCCESS);
}

pub(super) fn inspector(ui: &mut Ui, state: &mut AppState) {
    let events: Vec<_> = state
        .document
        .events
        .iter()
        .filter(|e| state.selected_events.contains(&e.id))
        .cloned()
        .collect();
    if events.is_empty() {
        ui.heading("Propiedades");
        ui.add_space(18.0);
        ui.label(egui::RichText::new("Selecciona un bloque").strong());
        ui.label("Ajusta su inicio y duración, o edita los keyframes de una propiedad.");
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new(
                "Arrastra el bloque para moverlo. Arrastra sus bordes para recortarlo.",
            )
            .small()
            .color(COLOR_TEXT_MUTED),
        );
        return;
    }
    if events.len() > 1 {
        ui.heading("Propiedades");
        ui.label(format!("{} elementos seleccionados", events.len()));
        ui.label("Selecciona un solo bloque para editar sus propiedades.");
        if ui.button("Eliminar selección").clicked() {
            super::delete_selected_events(state);
        }
        return;
    }
    let event = &events[0];
    let s = span(state, event);
    let draft_id = ui.id().with("fx_draft");
    let mut draft: Draft = ui
        .ctx()
        .data_mut(|d| d.get_temp(draft_id))
        .filter(|d: &Draft| &d.original == event)
        .unwrap_or_else(|| Draft {
            original: event.clone(),
            start: s.start,
            duration: s.duration,
            name: event.event_name.clone(),
            key: 0,
        });
    let changed =
        draft.start != s.start || draft.duration != s.duration || draft.name != event.event_name;
    let mut clip = options_ui::editable(&draft.name);
    if let Some(c) = &mut clip { if let Some(duration) = draft.duration { if c.duration != duration { c.resize(duration); } } }
    let has_targets = clip.as_ref().is_none_or(KeyframeClip::has_selected_targets);
    let apply_requested = ui
        .horizontal(|ui| {
            ui.heading("Propiedades");
            ui.add_enabled(
                changed && has_targets,
                egui::Button::new("Aplicar cambios").fill(COLOR_ACCENT_TEAL.gamma_multiply(0.35)),
            )
            .clicked()
        })
        .inner;
    ui.label(
        egui::RichText::new(
            clip.as_ref()
                .map(|c| c.target.label().to_owned())
                .unwrap_or_else(|| format_friendly_event_label(&event.event_name)),
        )
        .strong()
        .color(COLOR_ACCENT_TEAL),
    );
    egui::ScrollArea::vertical()
        .id_salt("effects_inspector_scroll")
        .max_height(ui.available_height().max(0.0))
        .auto_shrink([false,false])
        .show(ui, |ui| {
    ui.add_space(8.0);
    egui::Grid::new("fx_timing")
        .num_columns(2)
        .spacing([10.0, 8.0])
        .show(ui, |ui| {
            ui.label("Inicio");
            ui.add(
                egui::DragValue::new(&mut draft.start)
                    .range(0.0..=86400.0)
                    .speed(0.01)
                    .fixed_decimals(3)
                    .suffix(" s"),
            );
            ui.end_row();
            if let Some(duration) = &mut draft.duration {
                ui.label("Duración");
                if ui
                    .add(
                        egui::DragValue::new(duration)
                            .range(0.01..=86400.0)
                            .speed(0.01)
                            .fixed_decimals(3)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    if let Some(c) = &mut clip {
                        c.resize(*duration);
                    }
                }
                ui.end_row();
            } else {
                ui.label("Tipo");
                ui.label("Evento puntual");
                ui.end_row();
            }
        });
    ui.add_space(12.0);
    ui.separator();
    if let Some(c) = &mut clip {
        let mut animated = c.keys.len() > 1;
        if c.target != Property::ParticlesBurst && ui
            .checkbox(&mut animated, "Keyframes")
            .on_hover_text(
                "Anima esta propiedad a lo largo del bloque. Sin keyframes usa un valor fijo.",
            )
            .changed()
        {
            set_keyframes(c, animated, state.audio.playhead_seconds - draft.start);
            draft.key = 0;
        }
        if animated {
            ui.horizontal(|ui| {
                if ui
                    .button("+ En el cursor")
                    .on_hover_text("Añade un keyframe en el tiempo del cursor, dentro del bloque.")
                    .clicked()
                {
                    draft.key = c.insert(state.audio.playhead_seconds - draft.start);
                }
            });
            draft.key = draft.key.min(c.keys.len() - 1);
            ui.horizontal_wrapped(|ui| {
                for (i, key) in c.keys.iter().enumerate() {
                    if ui
                        .selectable_label(draft.key == i, format!("{:.2}s", key.time))
                        .clicked()
                    {
                        draft.key = i;
                    }
                }
            });
            ui.add_space(6.0);
            let index = draft.key;
            let min = if index == 0 {
                0.0
            } else {
                c.keys[index - 1].time + 0.001
            };
            let max = if index + 1 == c.keys.len() {
                c.duration
            } else {
                c.keys[index + 1].time - 0.001
            };
            let key = &mut c.keys[index];
            ui.horizontal(|ui| {
                ui.label("Tiempo local");
                ui.add(
                    egui::DragValue::new(&mut key.time)
                        .range(min..=max.max(min))
                        .speed(0.01)
                        .fixed_decimals(3)
                        .suffix(" s"),
                );
            });
            key_value_editor(ui, c.target, key);
            if c.target != Property::ParticlesStyle { ui.horizontal(|ui| {
                ui.label("Transición");
                egui::ComboBox::from_id_salt("fx_easing")
                    .selected_text(key.easing.label())
                    .show_ui(ui, |ui| {
                        for easing in Easing::ALL {
                            ui.selectable_value(&mut key.easing, easing, easing.label());
                        }
                    });
            }); }
            let key_time = key.time;
            ui.horizontal(|ui| {
                if ui.button("Ir al keyframe").clicked() {
                    state.audio.seek(draft.start + key_time);
                }
                if ui
                    .add_enabled(c.keys.len() > 1, egui::Button::new("Quitar keyframe"))
                    .clicked()
                {
                    c.keys.remove(index);
                    draft.key = index.saturating_sub(1);
                }
            });
        } else {
            key_value_editor(ui, c.target, &mut c.keys[0]);
        }
        effect_options(ui, c);
        options_ui::show(ui, c);
        if c.target != Property::ParticlesBurst { ui.checkbox(&mut c.hold, "Mantener valor al finalizar")
            .on_hover_text("Sin esta opción recupera el valor del juego al terminar el bloque.");
        } else { ui.small("La duración define la vida de la ráfaga; la cantidad se emite al inicio del bloque."); }
        if animated {
            ui.collapsing("Curva de animación", |ui| {
                curve_editor(ui, c, &mut draft.key)
            });
        }
        draft.name = c.event_name();
    } else {
        ui.label("Configuración");
        options_ui::legacy(ui, &mut draft.name);
        if matches!(parse_event_string(&event.event_name), EffectCategory::Background(BgEffect::Flash(_)))
            && ui
                .add_enabled(
                    matches!(parse_event_string(&draft.name), EffectCategory::Background(BgEffect::Flash(_))),
                    egui::Button::new("Aplicar a todos los flashes"),
                )
                .on_hover_text("Copia la duración y la configuración. Cada flash conserva su inicio.")
                .clicked()
        {
            apply_to_all_flashes(state, &mut draft, s.duration);
        }
        ui.collapsing("Código del evento", |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut draft.name)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
        });
    }
    if let Some(kind) = ShakeKind::from_name(&event.event_name) {
        let label = match kind {
            ShakeKind::Pulse => "Aplicar a todos los pulsos de temblor",
            ShakeKind::Continuous => "Aplicar a todos los shakes continuos",
        };
        if ui
            .add_enabled(ShakeKind::from_name(&draft.name) == Some(kind), egui::Button::new(label))
            .on_hover_text("Copia todos los ajustes y la duración. Cada bloque conserva su inicio.")
            .clicked()
        {
            apply_to_all_shakes(state, &mut draft, s.duration);
        }
    }
    ui.add_space(12.0);
    if apply_requested && clip.as_ref().is_none_or(KeyframeClip::has_selected_targets) {
        edit_span(state, &s, draft.start, draft.duration, &draft.name);
    }
    ui.horizontal(|ui| {
        if ui.button("Duplicar").clicked() {
            let dur = draft.duration.or(s.duration).unwrap_or(0.5);
            let tick = state.timing.seconds_to_tick(draft.start + dur);
            let duplicate = ChartEvent::new(tick, draft.name.clone());
            let id = duplicate.id;
            let track_id = state.event_track_assignments.get(&event.id).copied();
            let mut added = vec![duplicate];
            if let Some(stop_code) = stop_name(&draft.name) {
                let end_tick = state.timing.seconds_to_tick(draft.start + dur * 2.0);
                added.push(ChartEvent::new(end_tick.max(tick + 1), stop_code));
            }
            state
                .history
                .execute(Command::AddEvents { events: added }, &mut state.document);
            if let Some(tid) = track_id {
                state.event_track_assignments.insert(id, tid);
            }
            state.selected_events.clear();
            state.selected_events.insert(id);
        }
        if ui.button("Eliminar").clicked() {
            delete_clips(state);
        }
    });
        });
    ui.ctx().data_mut(|d| d.insert_temp(draft_id, draft));
}
fn key_value_editor(ui: &mut Ui, target: Property, key: &mut editor_core::keyframes::Keyframe) {
    if target == Property::ParticlesBurst {
        ui.horizontal_wrapped(|ui| { ui.label("Cantidad de partículas"); ui.add(egui::DragValue::new(&mut key.value).range(1.0..=500.0).speed(1).fixed_decimals(0)); });
        key.value=key.value.round();
    } else if target == Property::ParticlesStyle {
        const STYLES: [&str; 5] = ["Nieve (original)", "Lluvia", "Cielo estrellado", "Tormenta", "Viento"];
        let selected = (key.value.round() as usize).min(4);
        egui::ComboBox::from_id_salt("particle_style")
            .selected_text(STYLES[selected])
            .show_ui(ui, |ui| {
                for (index, label) in STYLES.iter().enumerate() {
                    ui.selectable_value(&mut key.value, index as f32, *label);
                }
            });
        key.easing = Easing::Step;
        ui.small("Las partículas conservan su reacción a la música. Los cambios de tipo son por pasos.");
    } else if target.is_color() {
        let mut rgb = parse_color(&key.color).unwrap_or([255; 3]);
        ui.horizontal(|ui| {
            ui.label("Color");
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                key.color = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
            }
            ui.monospace(&key.color);
        });
    } else {
        ui.horizontal(|ui| {
            ui.label(match target {
                Property::ElementsOpacity | Property::ParticlesOpacity | Property::Noise | Property::Vignette => "Opacidad",
                Property::ParticlesBurst => "Cantidad de partículas",
                Property::AudioSpectrum => "Opacidad del espectro",
                Property::Rain => "Partículas por segundo",
                Property::ParticlesEmission => "Multiplicador de emisión",
                Property::ElementsSpin => "Ángulo de giro",
                Property::ElementsPulse => "Amplitud del pulso",
                Property::ElementsFlash => "Intensidad del flash",
                Property::Blackout => "Oscuridad",
                Property::CameraShake
                | Property::ElementsDistortion
                | Property::BackgroundDistortion => "Intensidad",
                _ => "Valor",
            });
            ui.add(
                egui::DragValue::new(&mut key.value)
                    .range(target.range())
                    .speed(0.01)
                    .fixed_decimals(3),
            );
        });
    }
}
fn effect_options(ui: &mut Ui, clip: &mut KeyframeClip) {
    if clip.target.selects_elements() {
        ui.horizontal(|ui| {
            ui.label("Aplicar a");
            ui.selectable_value(&mut clip.all_elements, true, "Todos");
            if ui
                .selectable_label(!clip.all_elements, "A elección")
                .clicked()
            {
                if clip.all_elements && clip.elements.is_empty() {
                    clip.elements = ElementTarget::ALL.to_vec();
                }
                clip.all_elements = false;
            }
        });
        if !clip.all_elements {
            egui::Grid::new("fx_element_targets")
                .num_columns(2)
                .show(ui, |ui| {
                    for (i, target) in ElementTarget::ALL.into_iter().enumerate() {
                        let mut selected = clip.elements.contains(&target);
                        if ui.checkbox(&mut selected, target.label()).changed() {
                            clip.elements.retain(|entry| *entry != target);
                            if selected {
                                clip.elements.push(target);
                            }
                        }
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            if !clip.has_selected_targets() {
                ui.colored_label(COLOR_WARNING, "No hay elementos seleccionados.");
                ui.label("El efecto no se aplicará. Marca al menos uno o elige Todos.");
            }
        }
    }
    if clip.target.has_frequency() {
        ui.horizontal(|ui| {
            ui.label("Frecuencia");
            ui.add(
                egui::DragValue::new(&mut clip.frequency)
                    .range(0.1..=60.0)
                    .speed(0.1)
                    .suffix(if clip.target == Property::CameraShake {
                        " Hz"
                    } else {
                        " ondas"
                    }),
            );
        });
        if clip.target == Property::CameraShake {
            ui.horizontal(|ui| {
                ui.label("Ejes");
                egui::ComboBox::from_id_salt("fx_shake_axes")
                    .selected_text(clip.axis.label())
                    .show_ui(ui, |ui| {
                        for axis in ShakeAxis::ALL {
                            ui.selectable_value(&mut clip.axis, axis, axis.label());
                        }
                    });
            });
        } else {
            ui.horizontal(|ui| {
                ui.label("Velocidad");
                ui.add(
                    egui::DragValue::new(&mut clip.speed)
                        .range(0.0..=10.0)
                        .speed(0.05),
                );
            });
        }
    }
}
fn diamond(painter: &egui::Painter, center: Pos2, color: Color32, size: f32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            center + vec2(0.0, -size),
            center + vec2(size, 0.0),
            center + vec2(0.0, size),
            center + vec2(-size, 0.0),
        ],
        color,
        Stroke::new(1.0_f32, COLOR_PANEL),
    ));
}
fn curve_editor(ui: &mut Ui, clip: &KeyframeClip, selected: &mut usize) {
    let (response, painter) =
        ui.allocate_painter(vec2(ui.available_width(), 92.0), egui::Sense::click());
    let r = response.rect;
    painter.rect_filled(r, 4.0, COLOR_PANEL);
    let inner = r.shrink(10.0);
    let range = clip.target.range();
    let point = |key: &editor_core::keyframes::Keyframe| {
        Pos2::new(
            inner.left() + key.time / clip.duration.max(0.001) * inner.width(),
            if clip.target.is_color() {
                inner.center().y
            } else {
                inner.bottom()
                    - (key.value - *range.start()) / (*range.end() - *range.start())
                        * inner.height()
            },
        )
    };
    for i in 0..=4 {
        let y = inner.top() + inner.height() * i as f32 / 4.0;
        painter.line_segment(
            [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
            Stroke::new(1.0_f32, COLOR_BORDER),
        );
    }
    if !clip.target.is_color() {
        let points = (0..=100)
            .map(|i| point(&clip.sample(clip.duration * i as f32 / 100.0)))
            .collect();
        painter.add(egui::Shape::line(
            points,
            Stroke::new(1.5_f32, COLOR_ACCENT_TEAL),
        ));
    }
    for (i, key) in clip.keys.iter().enumerate() {
        let pos = point(key);
        let color = if clip.target.is_color() {
            let c = parse_color(&key.color).unwrap_or([255, 255, 255]);
            Color32::from_rgb(c[0], c[1], c[2])
        } else if *selected == i {
            COLOR_ACCENT_TEAL
        } else {
            COLOR_TEXT_PRIMARY
        };
        diamond(&painter, pos, color, 5.0);
        if response.clicked()
            && response
                .interact_pointer_pos()
                .is_some_and(|p| p.distance(pos) < 12.0)
        {
            *selected = i;
        }
    }
}

fn delete_clips(state: &mut AppState) {
    let mut events = Vec::new();
    for event in state
        .document
        .events
        .iter()
        .filter(|e| state.selected_events.contains(&e.id))
    {
        events.push(event.clone());
        if let Some(stop) = span(state, event).stop {
            events.push(stop);
        }
    }
    events.sort_by_key(|e| e.id);
    events.dedup_by_key(|e| e.id);
    if !events.is_empty() {
        state
            .history
            .execute(Command::DeleteEvents { events }, &mut state.document);
        state.selected_events.clear();
    }
}

#[derive(Clone)]
struct Drag {
    document: uuid::Uuid,
    span: Span,
    mode: u8,
    pointer_start: f32,
    start: f32,
    duration: Option<f32>,
}

impl Drag {
    fn update(&mut self, state: &AppState, pointer_time: f32, free: bool) {
        let delta = pointer_time - self.pointer_start;
        let snap_time = |sec: f32| {
            let tick = state.timing.seconds_to_tick(sec.max(0.0));
            state.timing.tick_to_seconds(if free {
                tick
            } else {
                state.snap.snap(tick, state.document.resolution).max(0)
            })
        };
        match self.mode {
            0 => self.start = snap_time(self.span.start + delta).max(0.0),
            1 => {
                let end = self.span.start + self.span.duration.unwrap();
                self.start = snap_time(self.span.start + delta).clamp(0.0, (end - 0.01).max(0.0));
                self.duration = Some((end - self.start).max(0.01));
            }
            _ => {
                self.duration = Some(
                    (snap_time(self.span.start + self.span.duration.unwrap() + delta)
                        - self.span.start)
                        .max(0.01),
                );
            }
        }
    }
}

pub(super) fn timeline(ui: &mut Ui, state: &mut AppState) {
    let view_id = ui.id().with(("fx_view_start", state.document.id));
    let drag_id = ui.id().with("fx_clip_drag");
    let mut view: f32 = ui.ctx().data_mut(|d| d.get_temp(view_id)).unwrap_or(0.0);
    let mut drag: Option<Drag> = ui.ctx().data_mut(|d| d.get_temp(drag_id));
    if ui.input(|i| !i.focused || i.key_pressed(egui::Key::Escape))
        || drag.as_ref().is_some_and(|d| {
            d.document != state.document.id
                || !state.document.events.contains(&d.span.event)
                || d.span
                    .stop
                    .as_ref()
                    .is_some_and(|stop| !state.document.events.contains(stop))
        })
        || ui.input(|i| !i.pointer.primary_down() && !i.pointer.primary_released())
    {
        drag = None;
    }
    let width = ui.available_width().max(1.0);
    let header = (width * 0.17).clamp(85.0, 155.0);
    let content_width = (width - header - ui.spacing().scroll.allocated_width()).max(1.0);
    let pps = state.pixels_per_second;
    let visible = content_width / pps;
    let max_view = (level_end(state) + 4.0 - visible).max(0.0).max(view);
    ui.horizontal_wrapped(|ui| {
        ui.strong("Línea de tiempo");
        ui.label(egui::RichText::new("?").color(COLOR_TEXT_MUTED)).on_hover_text(
            "Arrastra el centro de un bloque para moverlo y sus bordes para cambiar la duración. Alt: sin ajustar a la cuadrícula. Esc: cancelar.",
        );
        if ui.button("Ver cursor").clicked() {
            view = (state.audio.playhead_seconds - content_width / state.pixels_per_second * 0.5)
                .max(0.0);
        }
        if ui.button("Ajustar").clicked() {
            state.pixels_per_second = (content_width / level_end(state)).clamp(2.0, 500.0);
            view = 0.0;
        }
        ui.add(
            egui::Slider::new(&mut view, 0.0..=max_view.max(0.01))
                .show_value(false)
                .text("Desplazamiento"),
        );
    });
    let mut event_spans: Vec<_> = state
        .document
        .events
        .iter()
        .map(|e| span(state, e))
        .collect();
    event_spans.sort_by_key(|s| s.event.tick);
    let stops: std::collections::HashSet<_> = event_spans
        .iter()
        .filter_map(|s| s.stop.as_ref().map(|e| e.id))
        .collect();
    type TimelineRows = Vec<(String, Vec<(Span, usize)>, Vec<f32>)>;
    let mut rows: TimelineRows = Vec::new();
    for s in event_spans
        .into_iter()
        .filter(|s| !stops.contains(&s.event.id))
    {
        let label = KeyframeClip::parse(&s.event.event_name)
            .map(|c| c.target.label().to_owned())
            .unwrap_or_else(|| {
                match event_category_to_kind(&s.event.event_name) {
                    EffectTrackKind::Fondo => "Fondo y cámara",
                    EffectTrackKind::Ambiente => "Ambiente",
                    EffectTrackKind::Elementos => "Elementos",
                    EffectTrackKind::Color => "Colores",
                    EffectTrackKind::Secciones => "Secciones",
                    EffectTrackKind::Custom => "Otros",
                }
                .into()
            });
        let row = if let Some(i) = rows.iter().position(|r| r.0 == label) {
            i
        } else {
            rows.push((label, Vec::new(), Vec::new()));
            rows.len() - 1
        };
        let visual_duration = s.duration.unwrap_or(0.0).max(86.0 / pps);
        let lane = rows[row]
            .2
            .iter()
            .position(|end| *end <= s.start)
            .unwrap_or(rows[row].2.len());
        if lane == rows[row].2.len() {
            rows[row].2.push(0.0);
        }
        rows[row].2[lane] = s.start + visual_duration + 4.0 / pps;
        rows[row].1.push((s, lane));
    }
    let scroll = egui::ScrollArea::vertical()
        .id_salt("fx_rows")
        .drag_to_scroll(false)
        .auto_shrink([false, false]);
    scroll.show(ui, |ui| {
        let total = 58.0
            + rows
                .iter()
                .map(|r| r.2.len() as f32 * 34.0 + 8.0)
                .sum::<f32>();
        let (response, painter) = ui.allocate_painter(
            vec2(
                ui.available_width(),
                total.max(ui.available_height()).max(100.0),
            ),
            egui::Sense::hover(),
        );
        let r = response.rect;
        let left = r.left() + header;
        let track_rect = Rect::from_min_max(Pos2::new(left, r.top()), r.max);
        let visible_track = painter.clip_rect().intersect(track_rect);
        let track_painter = painter.with_clip_rect(visible_track);
        painter.rect_filled(r, 4.0, COLOR_PANEL);
        // Track the pointer independently of the moving/clipped block. This also
        // includes the last position delivered in the button-release frame.
        if let Some(d) = drag.as_mut() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                d.update(
                    state,
                    view + (pos.x - left) / pps,
                    ui.input(|i| i.modifiers.alt),
                );
            }
            ui.ctx().set_cursor_icon(if d.mode == 0 {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::ResizeHorizontal
            });
        }
        let x_for = |t: f32| left + (t - view) * pps;
        // Register the background first so clips take precedence over seeking.
        let seek_response = ui.interact(
            visible_track,
            ui.id().with("fx_seek"),
            egui::Sense::click_and_drag(),
        );
        if drag.is_none()
            && (seek_response.clicked_by(egui::PointerButton::Primary)
                || seek_response.dragged_by(egui::PointerButton::Primary)
                || seek_response.drag_stopped_by(egui::PointerButton::Primary))
        {
            if let Some(pos) = seek_response.interact_pointer_pos() {
                state.audio.seek((view + (pos.x - left) / pps).max(0.0));
            }
        }
        let step = if pps > 150.0 {
            0.5
        } else if pps > 60.0 {
            1.0
        } else if pps > 15.0 {
            5.0
        } else {
            15.0
        };
        let mut sec = (view / step).ceil() * step;
        while sec <= view + visible {
            let x = x_for(sec);
            track_painter.line_segment(
                [Pos2::new(x, r.top()), Pos2::new(x, r.bottom())],
                Stroke::new(1.0_f32, COLOR_BORDER),
            );
            track_painter.text(
                Pos2::new(x + 4.0, r.top() + 5.0),
                Align2::LEFT_TOP,
                format!("{}:{:04.1}", (sec / 60.0) as u32, sec % 60.0),
                egui::FontId::monospace(10.0),
                COLOR_TEXT_MUTED,
            );
            sec += step;
        }
        painter.text(
            Pos2::new(r.left() + 8.0, r.top() + 39.0),
            Align2::LEFT_CENTER,
            "Audio",
            egui::FontId::proportional(12.0),
            COLOR_TEXT_MUTED,
        );
        if let Some(wf) = &state.waveform {
            for pixel in 0..(width - header) as usize {
                let t = view + pixel as f32 / pps;
                if let Some(peak) = wf.peak_at(t, false) {
                    let x = left + pixel as f32;
                    track_painter.line_segment(
                        [
                            Pos2::new(x, r.top() + 40.0 - peak.max * 12.0),
                            Pos2::new(x, r.top() + 40.0 - peak.min * 12.0),
                        ],
                        Stroke::new(1.0_f32, COLOR_ACCENT_TEAL.gamma_multiply(0.55)),
                    );
                }
            }
        }
        let mut y = r.top() + 58.0;
        for (label, spans, lanes) in &rows {
            let height = lanes.len() as f32 * 34.0 + 8.0;
            painter.line_segment(
                [Pos2::new(r.left(), y), Pos2::new(r.right(), y)],
                Stroke::new(1.0_f32, COLOR_BORDER),
            );
            let label_rect = Rect::from_min_size(
                Pos2::new(r.left() + 8.0, y + 8.0),
                vec2(header - 16.0, height - 12.0),
            );
            let mut label_ui = ui.new_child(egui::UiBuilder::new().max_rect(label_rect));
            label_ui.set_clip_rect(ui.clip_rect().intersect(label_rect));
            label_ui.add(egui::Label::new(egui::RichText::new(label).size(11.0)).wrap());
            for (s, lane) in spans {
                let preview = drag.as_ref().filter(|d| d.span.event.id == s.event.id);
                let start = preview.map_or(s.start, |d| d.start);
                let duration = preview.and_then(|d| d.duration).or(s.duration);
                let x = x_for(start);
                let end = x_for(start + duration.unwrap_or(0.0));
                let block = Rect::from_min_size(
                    Pos2::new(x, y + 6.0 + *lane as f32 * 34.0),
                    vec2(
                        if duration.is_some() {
                            (end - x).max(12.0)
                        } else {
                            80.0
                        },
                        26.0,
                    ),
                );
                let hit = block.intersect(visible_track);
                if !hit.is_positive() {
                    continue;
                }
                let selected = state.selected_events.contains(&s.event.id);
                let is_key = KeyframeClip::parse(&s.event.event_name);
                let fill = if is_key.is_some() {
                    Color32::from_rgb(28, 69, 77)
                } else {
                    Color32::from_rgb(48, 48, 69)
                };
                track_painter.rect_filled(block, 4.0, fill);
                track_painter.rect_stroke(
                    block,
                    4.0,
                    Stroke::new(
                        if selected { 2.0_f32 } else { 1.0_f32 },
                        if selected {
                            COLOR_ACCENT_TEAL
                        } else {
                            COLOR_BORDER
                        },
                    ),
                );
                let title = is_key.as_ref().map_or_else(
                    || format_friendly_event_label(&s.event.event_name),
                    |c| {
                        format!(
                            "{} · {:.2}s",
                            c.target.label(),
                            duration.unwrap_or(c.duration)
                        )
                    },
                );
                let clipped = track_painter
                    .with_clip_rect(track_painter.clip_rect().intersect(block.shrink(5.0)));
                clipped.text(
                    block.left_center() + vec2(8.0, -2.0),
                    Align2::LEFT_CENTER,
                    title,
                    egui::FontId::proportional(11.0),
                    COLOR_TEXT_PRIMARY,
                );
                if let Some(c) = is_key.filter(|c| c.keys.len() > 1) {
                    for k in &c.keys {
                        diamond(
                            &track_painter,
                            Pos2::new(x_for(start + k.time), block.bottom() - 4.0),
                            COLOR_ACCENT_TEAL,
                            3.5,
                        );
                    }
                }
                if selected && duration.is_some() {
                    for edge in [block.left() + 3.0, block.right() - 3.0] {
                        track_painter.line_segment(
                            [
                                Pos2::new(edge, block.top() + 6.0),
                                Pos2::new(edge, block.bottom() - 6.0),
                            ],
                            Stroke::new(2.0_f32, COLOR_TEXT_PRIMARY),
                        );
                    }
                }
                let clip_response =
                    ui.interact(hit, ui.id().with(s.event.id), egui::Sense::click_and_drag());
                let edge_width = (block.width() * 0.25).min(7.0);
                if clip_response.hovered() {
                    let edge = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
                        duration.is_some()
                            && (p.x - block.left() < edge_width || block.right() - p.x < edge_width)
                    });
                    ui.ctx().set_cursor_icon(if edge {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::Grab
                    });
                }
                if clip_response.clicked() {
                    if !ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
                        state.selected_events.clear();
                    }
                    if !state.selected_events.insert(s.event.id) {
                        state.selected_events.remove(&s.event.id);
                    }
                }
                if clip_response.drag_started_by(egui::PointerButton::Primary) {
                    let origin = ui
                        .input(|i| i.pointer.press_origin())
                        .unwrap_or(block.center());
                    let mode = if duration.is_some() && origin.x - block.left() < edge_width {
                        1
                    } else if duration.is_some() && block.right() - origin.x < edge_width {
                        2
                    } else {
                        0
                    };
                    drag = Some(Drag {
                        document: state.document.id,
                        span: s.clone(),
                        mode,
                        pointer_start: view + (origin.x - left) / pps,
                        start: s.start,
                        duration: s.duration,
                    });
                    if let (Some(d), Some(pos)) =
                        (drag.as_mut(), clip_response.interact_pointer_pos())
                    {
                        d.update(
                            state,
                            view + (pos.x - left) / pps,
                            ui.input(|i| i.modifiers.alt),
                        );
                    }
                    ui.ctx().request_repaint();
                    state.selected_events.clear();
                    state.selected_events.insert(s.event.id);
                }
                clip_response.context_menu(|ui| {
                    if ui.button("Eliminar bloque").clicked() {
                        state.selected_events.clear();
                        state.selected_events.insert(s.event.id);
                        delete_clips(state);
                        ui.close_menu();
                    }
                });
            }
            y += height;
        }
        let play_x = x_for(state.audio.playhead_seconds);
        track_painter.line_segment(
            [Pos2::new(play_x, r.top()), Pos2::new(play_x, r.bottom())],
            Stroke::new(2.0_f32, COLOR_ACCENT_TEAL),
        );
        diamond(
            &track_painter,
            Pos2::new(play_x, r.top() + 5.0),
            COLOR_ACCENT_TEAL,
            6.0,
        );
        if rows.is_empty() {
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                "Añade un efecto desde el catálogo",
                egui::FontId::proportional(14.0),
                COLOR_TEXT_MUTED,
            );
        }
        if response.contains_pointer() && drag.is_none() {
            let delta = ui.input(|i| i.smooth_scroll_delta.x);
            view = (view - delta / pps).max(0.0);
        }
    });
    if ui.input(|i| i.pointer.primary_released()) {
        if let Some(d) = drag.take() {
            edit_span(
                state,
                &d.span,
                d.start,
                d.duration,
                &d.span.event.event_name,
            );
        }
    }
    if !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete)) {
        delete_clips(state);
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(view_id, view);
        if let Some(drag) = drag {
            d.insert_temp(drag_id, drag);
        } else {
            d.remove::<Drag>(drag_id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_resizing_and_undo_keep_continuous_clip_atomic() {
        let mut state = AppState::new();
        state.document.events = vec![
            ChartEvent::new(192, "bg.rain.start"),
            ChartEvent::new(960, "bg.rain.stop"),
        ];
        let original = state.document.events.clone();
        let s = span(&state, &original[0]);
        edit_span(&mut state, &s, 2.0, Some(3.0), &s.event.event_name);
        assert_eq!(state.document.events[0].tick, 768);
        assert_eq!(state.document.events[1].tick, 1920);
        state.history.undo(&mut state.document);
        assert_eq!(state.document.events, original);
    }
    #[test]
    fn resizing_keyframes_scales_keys_and_preserves_identity() {
        let mut state = AppState::new();
        let event = ChartEvent::new(0, KeyframeClip::new(Property::CameraZoom).event_name());
        let id = event.id;
        state.document.events = vec![event.clone()];
        let s = span(&state, &event);
        edit_span(&mut state, &s, 1.0, Some(8.0), &event.event_name);
        let result = &state.document.events[0];
        assert_eq!(result.id, id);
        let c = KeyframeClip::parse(&result.event_name).unwrap();
        assert_eq!(c.duration, 8.0);
        assert_eq!(c.keys[1].time, 8.0);
        state.history.undo(&mut state.document);
        assert_eq!(state.document.events[0], event);
    }

    #[test]
    fn bulk_shake_settings_keep_start_times_and_do_not_cross_types() {
        let mut state = AppState::new();
        let original_clip = KeyframeClip::new(Property::CameraShake);
        state.document.events = vec![
            ChartEvent::new(192, "bg.shake"),
            ChartEvent::new(384, "cam.shake=0.5"),
            ChartEvent::new(576, original_clip.event_name()),
            ChartEvent::new(768, original_clip.event_name()),
            ChartEvent::new(960, KeyframeClip::new(Property::ElementsShake).event_name()),
        ];
        let original = state.document.events.clone();
        let mut pulse = Draft {
            original: original[0].clone(),
            start: 9.0,
            duration: Some(0.7),
            name: "bg.shake(intensity=2.00,freq=25.0,axis=x,decay=exp)".into(),
            key: 0,
        };
        apply_to_all_shakes(&mut state, &mut pulse, Some(0.35));
        assert_eq!(state.document.events[0].event_name, "bg.shake(intensity=2.00,dur=0.70,freq=25.0,axis=x,decay=exp)");
        assert_eq!(state.document.events[1].event_name, "cam.shake(intensity=2.00,dur=0.70,freq=25.0,axis=x,decay=exp)");
        assert_eq!(state.document.events[2..], original[2..]);
        let with_pulses = state.document.events.clone();

        let mut clip = original_clip;
        clip.resize(2.0);
        clip.axis = ShakeAxis::Rotation;
        clip.frequency = 13.0;
        clip.hold = true;
        clip.keys[1].value = 0.9;
        let name = clip.event_name();
        let mut continuous = Draft {
            original: original[2].clone(),
            start: 13.0,
            duration: Some(clip.duration),
            name: name.clone(),
            key: 0,
        };
        apply_to_all_shakes(&mut state, &mut continuous, Some(4.0));
        assert_eq!(state.document.events[0..2], with_pulses[0..2]);
        assert_eq!(state.document.events[2].event_name, name);
        assert_eq!(state.document.events[3].event_name, name);
        assert_eq!(state.document.events[4], original[4]);
        for (event, before) in state.document.events.iter().zip(&original) {
            assert_eq!((event.id, event.tick), (before.id, before.tick));
        }

        state.history.undo(&mut state.document);
        assert_eq!(state.document.events, with_pulses);
        state.history.undo(&mut state.document);
        assert_eq!(state.document.events, original);
    }
}
