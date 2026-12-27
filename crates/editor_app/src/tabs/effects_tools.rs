//! Native tools for arranging and reviewing the game's event vocabulary.
use crate::compact::FitScreen;
use crate::app_state::AppState;
use crate::theme::*;
use editor_core::commands::Command;
use editor_core::document::ChartEvent;
use editor_core::effect_generator::*;
use egui::{Color32, Context, Id, Ui};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolPage {
    Generator,
    Palette,
    Placed,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    All,
    Background,
    ScreenFilters,
    Elements,
    Sections,
    Vocals,
    Legacy,
}
impl Category {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Background,
        Self::ScreenFilters,
        Self::Elements,
        Self::Sections,
        Self::Vocals,
        Self::Legacy,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::All => "Todos",
            Self::Background => "Fondo y cámara",
            Self::ScreenFilters => "Pantalla y nivel",
            Self::Elements => "Elementos",
            Self::Sections => "Secciones",
            Self::Vocals => "Voces",
            Self::Legacy => "Legacy",
        }
    }
}
#[derive(Clone, Copy)]
enum Parameter {
    None,
    Color(&'static str),
    Text(&'static str),
    Number(&'static str),
}
struct Entry {
    label: &'static str,
    code: &'static str,
    category: Category,
    help: &'static str,
    parameter: Parameter,
}
const ENTRIES: &[Entry] = &[
    Entry {
        label: "Flash de fondo",
        code: "bg.flash",
        category: Category::Background,
        help: "Destello luminoso blanco básico que se desvanece.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Flash de color",
        code: "bg.flash=",
        category: Category::Background,
        help: "Destello con color hex o combinación (#HEX1,#HEX2).",
        parameter: Parameter::Color("#00F0FF"),
    },
    Entry {
        label: "Flash combinado (Dual Color)",
        code: "bg.flash=#FF007F,#00F0FF,0.40",
        category: Category::Background,
        help: "Destello con transición entre dos colores (#HEX1,#HEX2,dur).",
        parameter: Parameter::None,
    },
    Entry {
        label: "Pulso de temblor",
        code: "bg.shake",
        category: Category::Background,
        help: "Sacudida breve de cámara estándar.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Pulso de temblor configurable",
        code: "bg.shake(intensity=1.5,dur=0.4,axis=xy)",
        category: Category::Background,
        help: "Sacudida con intensidad, duración, frecuencia y ejes.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Zoom de cámara",
        code: "bg.zoom",
        category: Category::Background,
        help: "Acercamiento y retorno a la escala original.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Bop de cámara",
        code: "bg.bop=",
        category: Category::Background,
        help: "Rebote individual; multiplicador de intensidad.",
        parameter: Parameter::Number("1.0"),
    },
    Entry {
        label: "Iniciar bop continuo",
        code: "bg.bop.start=",
        category: Category::Background,
        help: "Rebotes rítmicos hasta un evento de parada.",
        parameter: Parameter::Number("1.0"),
    },
    Entry {
        label: "Detener bop",
        code: "bg.bop.stop",
        category: Category::Background,
        help: "Detiene los rebotes continuos.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Intervalo de bop",
        code: "bg.bop.interval=",
        category: Category::Background,
        help: "Pulsos entre rebotes, de 1 a 16.",
        parameter: Parameter::Number("2"),
    },
    Entry {
        label: "Estroboscópico",
        code: "bg.strobe",
        category: Category::Background,
        help: "Ráfaga de destellos rápidos.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Explosión de partículas",
        code: "bg.particles.burst",
        category: Category::Background,
        help: "Emite un estallido de partículas.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Iniciar partículas",
        code: "bg.particles.start",
        category: Category::Background,
        help: "Activa la emisión continua de partículas.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Detener partículas",
        code: "bg.particles.stop",
        category: Category::Background,
        help: "Detiene la emisión de partículas.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Iniciar lluvia",
        code: "bg.rain.start",
        category: Category::Background,
        help: "Activa la lluvia de fondo.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Detener lluvia",
        code: "bg.rain.stop",
        category: Category::Background,
        help: "Detiene la lluvia.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Color de fondo",
        code: "bg.color=",
        category: Category::Background,
        help: "Transición del tema de fondo al color indicado.",
        parameter: Parameter::Color("#9333EA"),
    },
    Entry {
        label: "Iniciar viñeta (Nivel / Tramo)",
        code: "bg.vignette.start",
        category: Category::ScreenFilters,
        help: "Mantiene la viñeta activa a lo largo del nivel o hasta un bg.vignette.stop.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Detener viñeta",
        code: "bg.vignette.stop",
        category: Category::ScreenFilters,
        help: "Detiene la viñeta continua.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Viñeta con duración",
        code: "bg.vignette",
        category: Category::ScreenFilters,
        help: "Oscurecimiento radial en los bordes con duración configurable.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Iniciar ruido / estática (Nivel / Tramo)",
        code: "bg.noise.start",
        category: Category::ScreenFilters,
        help: "Mantiene el efecto de ruido/estática a lo largo del nivel o hasta bg.noise.stop.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Detener ruido / estática",
        code: "bg.noise.stop",
        category: Category::ScreenFilters,
        help: "Detiene el efecto de ruido continuo.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Grano de película (continuo)",
        code: "bg.noise.start(mode=film,intensity=0.35,scale=1.00,density=0.45,speed=24.0,chroma=0.00)",
        category: Category::ScreenFilters,
        help: "Grano tipo editor de foto/video, píxel a píxel y más visible en medios tonos. Detén con bg.noise.stop.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Ruido / Estática con duración",
        code: "bg.noise",
        category: Category::ScreenFilters,
        help: "Interferencia de estática o grano analógico con duración configurable.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Pulso de elementos",
        code: "el.pulse",
        category: Category::Elements,
        help: "Pulso de escala en receptores y elementos.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Giro de elementos",
        code: "el.spin",
        category: Category::Elements,
        help: "Rotación breve con retorno.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Flash de elementos",
        code: "el.flash",
        category: Category::Elements,
        help: "Destello de teclas y notas.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Temblor de elementos",
        code: "el.shake",
        category: Category::Elements,
        help: "Vibración de posición de los receptores.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Color de elementos",
        code: "el.color=",
        category: Category::Elements,
        help: "Cambia el color de las teclas y elementos.",
        parameter: Parameter::Color("#06B6D4"),
    },
    Entry {
        label: "Intro",
        code: "section ",
        category: Category::Sections,
        help: "Marca el inicio de la introducción.",
        parameter: Parameter::Text("Intro"),
    },
    Entry {
        label: "Verso",
        code: "section ",
        category: Category::Sections,
        help: "Marca un verso de la canción.",
        parameter: Parameter::Text("Verse 1"),
    },
    Entry {
        label: "Coro / Estribillo",
        code: "section ",
        category: Category::Sections,
        help: "Marca un coro o drop.",
        parameter: Parameter::Text("Chorus"),
    },
    Entry {
        label: "Solo",
        code: "section ",
        category: Category::Sections,
        help: "Marca un solo instrumental.",
        parameter: Parameter::Text("Solo"),
    },
    Entry {
        label: "Puente",
        code: "section ",
        category: Category::Sections,
        help: "Marca un puente.",
        parameter: Parameter::Text("Bridge"),
    },
    Entry {
        label: "Outro / Final",
        code: "section ",
        category: Category::Sections,
        help: "Marca el desenlace de la canción.",
        parameter: Parameter::Text("Outro"),
    },
    Entry {
        label: "Inicio de frase vocal",
        code: "phrase_start",
        category: Category::Vocals,
        help: "Marcador vocal conservado al importar y exportar.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Fin de frase vocal",
        code: "phrase_end",
        category: Category::Vocals,
        help: "Cierra una frase vocal.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Letra / Sílaba vocal",
        code: "lyric ",
        category: Category::Vocals,
        help: "Palabra o sílaba; usa '-' para una sílaba conectada.",
        parameter: Parameter::Text("La-"),
    },
    Entry {
        label: "Pulso legacy",
        code: "pulse",
        category: Category::Legacy,
        help: "Evento de pulso compatible con charts anteriores.",
        parameter: Parameter::None,
    },
    Entry {
        label: "Color de tema legacy",
        code: "color=",
        category: Category::Legacy,
        help: "Cambia el color del tema.",
        parameter: Parameter::Color("#00D2FF"),
    },
    Entry {
        label: "Color de elementos legacy",
        code: "elementcolor=",
        category: Category::Legacy,
        help: "Cambia el color de los elementos.",
        parameter: Parameter::Color("#FFFFFF"),
    },
];

#[derive(Clone)]
struct ToolsState {
    open: bool,
    page: ToolPage,
    category: Category,
    search: String,
    parameters: HashMap<usize, String>,
    options: EffectGenerationOptions,
    draft: Option<EffectPlan>,
    error: Option<String>,
    custom_event: String,
    confirm_clear: bool,
}
impl Default for ToolsState {
    fn default() -> Self {
        Self {
            open: false,
            page: ToolPage::Generator,
            category: Category::All,
            search: String::new(),
            parameters: HashMap::new(),
            options: Default::default(),
            draft: None,
            error: None,
            custom_event: "bg.flash".into(),
            confirm_clear: false,
        }
    }
}
fn storage_id() -> Id {
    Id::new("native_effect_tools")
}
pub fn open(ctx: &Context) {
    let mut tools = ctx
        .data_mut(|data| data.get_temp::<ToolsState>(storage_id()))
        .unwrap_or_default();
    tools.open = true;
    ctx.data_mut(|data| data.insert_temp(storage_id(), tools));
}

pub fn show_window(ctx: &Context, state: &mut AppState) {
    let mut tools = ctx
        .data_mut(|data| data.get_temp::<ToolsState>(storage_id()))
        .unwrap_or_default();
    if !tools.open {
        return;
    }
    if tools
        .draft
        .as_ref()
        .is_some_and(|draft| draft.document_id != state.document.id)
    {
        tools.draft = None;
        tools.error = None;
    }
    let mut is_open = tools.open;
    egui::Window::new("Efectos visuales Unity")
        .id(Id::new("native_effect_tools_window"))
        .open(&mut is_open)
        .default_width(680.0)
        .max_width((ctx.screen_rect().width() - 40.0).max(300.0))
        .max_height((ctx.screen_rect().height() - 110.0).max(300.0))
        .vscroll(true)
        .fit(ctx).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut tools.page, ToolPage::Generator, "Auto-Generador");
                ui.selectable_value(&mut tools.page, ToolPage::Palette, "Paleta Manual");
                ui.selectable_value(&mut tools.page, ToolPage::Placed, "Colocados");
            });
            ui.separator();
            match tools.page {
                ToolPage::Generator => generator(ui, state, &mut tools),
                ToolPage::Palette => palette(ui, state, &mut tools),
                ToolPage::Placed => placed(ui, state, &mut tools),
            }
            if let Some(error) = &tools.error {
                ui.colored_label(COLOR_WARNING, error);
            }
        });
    tools.open = is_open;
    if !is_open {
        tools.draft = None;
        tools.confirm_clear = false;
    }
    ctx.data_mut(|data| data.insert_temp(storage_id(), tools));
}

fn generator(ui: &mut Ui, state: &mut AppState, tools: &mut ToolsState) {
    ui.label(
        "Crea efectos sincronizados con los pulsos, acordes y secciones de las pistas elegidas.",
    );
    let previous = tools.options.clone();
    ui.horizontal_wrapped(|ui| {
        ui.label("Estilo:");
        egui::ComboBox::from_id_salt("auto_effect_preset")
            .selected_text(tools.options.preset.label())
            .show_ui(ui, |ui| {
                for preset in EffectPreset::ALL {
                    ui.selectable_value(&mut tools.options.preset, preset, preset.label());
                }
            });
        ui.label("Intensidad:");
        egui::ComboBox::from_id_salt("auto_effect_intensity")
            .selected_text(tools.options.intensity.label())
            .show_ui(ui, |ui| {
                for intensity in EffectIntensity::ALL {
                    ui.selectable_value(&mut tools.options.intensity, intensity, intensity.label());
                }
            });
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Paleta:");
        egui::ComboBox::from_id_salt("auto_effect_colors")
            .selected_text(tools.options.palette.label())
            .show_ui(ui, |ui| {
                for palette in EffectPalette::ALL {
                    ui.selectable_value(&mut tools.options.palette, palette, palette.label());
                }
            });
        ui.label("Semilla:");
        ui.add(egui::DragValue::new(&mut tools.options.seed).speed(1.0))
            .on_hover_text("La misma semilla y opciones producen el mismo arreglo de efectos.");
    });
    ui.collapsing("Pistas para analizar", |ui| {
        let mut all = tools.options.track_indices.is_none();
        if ui.checkbox(&mut all, "Todas las pistas").changed() {
            tools.options.track_indices = if all {
                None
            } else {
                Some(vec![state.document.active_track_index])
            };
        }
        if let Some(indices) = &mut tools.options.track_indices {
            for (index, track) in state.document.tracks.iter().enumerate() {
                let mut included = indices.contains(&index);
                if ui.checkbox(&mut included, &track.name).changed() {
                    if included {
                        indices.push(index);
                    } else {
                        indices.retain(|i| *i != index);
                    }
                }
            }
        }
    });
    ui.checkbox(
        &mut tools.options.add_chords_shake,
        "Vibración de cámara en acordes",
    );
    ui.checkbox(
        &mut tools.options.add_flashes_on_downbeats,
        "Destellos en compases y caídas",
    );
    ui.checkbox(
        &mut tools.options.add_particle_bursts,
        "Ráfagas de partículas en coros y solos",
    );
    ui.checkbox(
        &mut tools.options.add_dynamic_theme_colors,
        "Cambiar el color por sección",
    );
    ui.checkbox(
        &mut tools.options.add_rain_on_mellow_sections,
        "Lluvia en puentes y secciones lentas",
    );
    ui.checkbox(
        &mut tools.options.generate_sections_if_missing,
        "Crear secciones si no hay marcadores",
    );
    ui.checkbox(
        &mut tools.options.replace_existing,
        "Reemplazar los efectos visuales existentes",
    )
    .on_hover_text("Conserva secciones, frases vocales, letras y eventos personalizados.");
    if tools.options != previous {
        tools.draft = None;
        tools.error = None;
    }
    ui.separator();
    if ui.button("Generar y revisar resultado").clicked() {
        match generate_effects(&state.document, &tools.options) {
            Ok(plan) => {
                tools.draft = Some(plan);
                tools.error = None;
            }
            Err(error) => {
                tools.error = Some(error);
                tools.draft = None;
            }
        }
    }
    if let Some(plan) = tools.draft.clone() {
        ui.separator();
        ui.strong(format!(
            "Borrador: {} nuevos · {} reemplazados",
            plan.added.len(),
            plan.removed.len()
        ));
        ui.label(format!(
            "{} notas analizadas en {} pistas · hasta {:.2} s",
            plan.notes_analysed,
            plan.tracks_analysed,
            state.timing.tick_to_seconds(plan.end_tick)
        ));
        let fresh =
            plan.document_id == state.document.id && plan.revision == state.document.revision;
        if !fresh {
            ui.colored_label(
                COLOR_WARNING,
                "La canción cambió. Genera de nuevo antes de aplicar.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    fresh && (!plan.added.is_empty() || !plan.removed.is_empty()),
                    egui::Button::new("Aplicar efectos"),
                )
                .clicked()
            {
                let ids = plan.added.iter().map(|e| e.id).collect();
                state.history.execute(
                    Command::Batch(vec![
                        Command::DeleteEvents {
                            events: plan.removed.clone(),
                        },
                        Command::AddEvents {
                            events: plan.added.clone(),
                        },
                    ]),
                    &mut state.document,
                );
                state.selected_events = ids;
                state.set_status(
                    "Arreglo de efectos aplicado. Puedes deshacerlo en un paso.",
                    COLOR_ACCENT_TEAL,
                );
                tools.draft = None;
            }
            if ui.button("Cancelar borrador").clicked() {
                tools.draft = None;
            }
        });
        if tools.draft.is_some() {
            ui.collapsing("Revisar eventos del borrador", |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("auto_effect_draft_scroll")
                    .max_height(210.0)
                    .show(ui, |ui| {
                        for event in &plan.added {
                            ui.horizontal_wrapped(|ui| {
                                ui.monospace(format!(
                                    "{}t · {:.2}s",
                                    event.tick,
                                    state.timing.tick_to_seconds(event.tick)
                                ));
                                ui.label(&event.event_name);
                                if ui.small_button("Ir").clicked() {
                                    state.audio.seek(state.timing.tick_to_seconds(event.tick));
                                }
                            });
                        }
                    });
            });
        }
    }
}

fn palette(ui: &mut Ui, state: &mut AppState, tools: &mut ToolsState) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Categoría:");
        egui::ComboBox::from_id_salt("effect_palette_category")
            .selected_text(tools.category.label())
            .show_ui(ui, |ui| {
                for category in Category::ALL {
                    ui.selectable_value(&mut tools.category, category, category.label());
                }
            });
        ui.add(egui::TextEdit::singleline(&mut tools.search).hint_text("Buscar efecto..."));
    });
    let tick = state
        .snap
        .snap(
            state.timing.seconds_to_tick(state.audio.playhead_seconds),
            state.document.resolution,
        )
        .max(0);
    ui.label(format!(
        "Estampar en el cursor: tick {tick} · {:.3} s",
        state.timing.tick_to_seconds(tick)
    ));
    let query = tools.search.to_lowercase();
    for (index, entry) in ENTRIES.iter().enumerate() {
        if tools.category != Category::All && entry.category != tools.category {
            continue;
        }
        if !query.is_empty()
            && !format!("{} {} {}", entry.label, entry.code, entry.help)
                .to_lowercase()
                .contains(&query)
        {
            continue;
        }
        ui.push_id(index, |ui| {
            ui.group(|ui| {
                ui.label(egui::RichText::new(entry.label).strong());
                ui.label(egui::RichText::new(entry.help).color(COLOR_TEXT_MUTED));
                let parameter =
                    tools
                        .parameters
                        .entry(index)
                        .or_insert_with(|| match entry.parameter {
                            Parameter::None => String::new(),
                            Parameter::Color(value)
                            | Parameter::Text(value)
                            | Parameter::Number(value) => value.to_owned(),
                        });
                ui.horizontal_wrapped(|ui| {
                    match entry.parameter {
                        Parameter::None => {
                            ui.monospace(entry.code);
                        }
                        Parameter::Color(_) => {
                            let mut rgba = parse_color(parameter).unwrap_or([255, 255, 255, 255]);
                            if ui.color_edit_button_srgba_unmultiplied(&mut rgba).changed() {
                                *parameter = color_hex(rgba);
                            }
                            ui.add(egui::TextEdit::singleline(parameter).desired_width(90.0));
                        }
                        Parameter::Text(_) => {
                            ui.add(egui::TextEdit::singleline(parameter).desired_width(190.0));
                        }
                        Parameter::Number(_) => {
                            ui.add(egui::TextEdit::singleline(parameter).desired_width(90.0));
                        }
                    }
                    let valid = parameter_is_valid(entry, parameter);
                    if ui
                        .add_enabled(valid, egui::Button::new("Estampar"))
                        .clicked()
                    {
                        stamp(state, tick, format!("{}{}", entry.code, parameter.trim()));
                    }
                    if !valid {
                        ui.colored_label(COLOR_WARNING, "Parámetro inválido");
                    }
                });
            });
        });
    }
    ui.separator();
    ui.label("Evento personalizado:");
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut tools.custom_event).desired_width(300.0));
        if ui
            .add_enabled(
                !tools.custom_event.trim().is_empty(),
                egui::Button::new("Añadir personalizado"),
            )
            .clicked()
        {
            stamp(state, tick, tools.custom_event.trim().to_owned());
        }
    });
}

fn placed(ui: &mut Ui, state: &mut AppState, tools: &mut ToolsState) {
    let placed_count = state
        .document
        .events
        .iter()
        .filter(|e| is_palette_event(&e.event_name))
        .count();
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{placed_count} efectos y secciones colocados"));
        if ui
            .add_enabled(
                placed_count > 0,
                egui::Button::new("Limpiar efectos y secciones..."),
            )
            .clicked()
        {
            tools.confirm_clear = true;
        }
    });
    if tools.confirm_clear {
        ui.group(|ui| {
            ui.label("¿Eliminar todos los efectos visuales y marcadores de sección? Las voces y eventos personalizados se conservan.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Eliminar efectos y secciones").clicked() {
                    let events: Vec<_> = state.document.events.iter().filter(|e| is_palette_event(&e.event_name)).cloned().collect();
                    if !events.is_empty() { state.history.execute(Command::DeleteEvents { events }, &mut state.document); }
                    state.selected_events.clear(); tools.confirm_clear = false; tools.draft = None;
                    state.set_status("Efectos y secciones eliminados. Puedes deshacerlo.", COLOR_WARNING);
                }
                if ui.button("Conservar efectos").clicked() { tools.confirm_clear = false; }
            });
        });
    }
    ui.add(egui::TextEdit::singleline(&mut tools.search).hint_text("Buscar evento colocado..."));
    let query = tools.search.to_lowercase();
    let mut events = state.document.events.clone();
    events.sort_by_key(|e| e.tick);
    for event in events
        .iter()
        .filter(|e| query.is_empty() || e.event_name.to_lowercase().contains(&query))
    {
        ui.push_id(event.id, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(
                        state.selected_events.contains(&event.id),
                        format!(
                            "{}t · {:.2}s",
                            event.tick,
                            state.timing.tick_to_seconds(event.tick)
                        ),
                    )
                    .clicked()
                {
                    state.selected_events.clear();
                    state.selected_events.insert(event.id);
                }
                ui.label(&event.event_name);
                if let Some((_, hex)) = event.event_name.split_once('=') {
                    if let Some(color) = parse_color(hex) {
                        ui.colored_label(
                            Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]),
                            "■",
                        );
                    }
                }
                if ui.small_button("Ir").clicked() {
                    state.audio.seek(state.timing.tick_to_seconds(event.tick));
                }
                if ui.small_button("Eliminar").clicked() {
                    state.history.execute(
                        Command::DeleteEvents {
                            events: vec![event.clone()],
                        },
                        &mut state.document,
                    );
                    state.selected_events.remove(&event.id);
                }
            });
        });
    }
}

fn stamp(state: &mut AppState, tick: i64, name: String) {
    let event = ChartEvent::new(tick, &name);
    let id = event.id;
    state.history.execute(
        Command::AddEvents {
            events: vec![event],
        },
        &mut state.document,
    );
    state.selected_events.clear();
    state.selected_events.insert(id);
    state.set_status(
        format!("Evento '{name}' añadido en tick {tick}"),
        COLOR_ACCENT_TEAL,
    );
}
fn parameter_is_valid(entry: &Entry, value: &str) -> bool {
    match entry.parameter {
        Parameter::None => true,
        Parameter::Color(_) => parse_color(value).is_some(),
        Parameter::Text(_) => !value.trim().is_empty(),
        Parameter::Number(_) => {
            if entry.code == "bg.bop.interval=" {
                value.parse::<u32>().is_ok_and(|v| (1..=16).contains(&v))
            } else {
                value
                    .parse::<f32>()
                    .is_ok_and(|v| v.is_finite() && (0.0..=5.0).contains(&v))
            }
        }
    }
}
fn parse_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.trim().strip_prefix('#')?;
    if !hex.is_ascii() || ![6, 8].contains(&hex.len()) {
        return None;
    }
    let mut color = [255; 4];
    for (index, channel) in color.iter_mut().enumerate().take(hex.len() / 2) {
        *channel = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(color)
}
fn color_hex(color: [u8; 4]) -> String {
    if color[3] == 255 {
        format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            color[0], color[1], color[2], color[3]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Event, Modifiers, PointerButton, RawInput, Rect, Shape};
    #[test]
    fn palette_has_real_unity_events_and_vocal_parameters_keep_their_prefix() {
        for entry in ENTRIES {
            let parameter = match entry.parameter {
                Parameter::None => "",
                Parameter::Color(v) | Parameter::Number(v) | Parameter::Text(v) => v,
            };
            assert!(parameter_is_valid(entry, parameter), "{}", entry.label);
            let name = format!("{}{}", entry.code, parameter);
            if entry.category != Category::Vocals {
                assert!(is_palette_event(&name), "{name}");
            }
        }
        let lyric = ENTRIES
            .iter()
            .find(|e| e.label == "Letra / Sílaba vocal")
            .unwrap();
        assert_eq!(format!("{}{}", lyric.code, "Hola-"), "lyric Hola-");
        assert!(parse_color("#ééé").is_none());
        assert!(parse_color("#FFFFFF").is_some());
    }

    fn frame(
        ctx: &Context,
        state: &mut AppState,
        tools: &mut ToolsState,
        events: Vec<Event>,
    ) -> Vec<(String, Rect)> {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 1200.0))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| generator(ui, state, tools));
            },
        );
        fn collect(shape: &Shape, result: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, result);
                    }
                }
                Shape::Text(text) => result.push((
                    text.galley.text().to_owned(),
                    Rect::from_min_size(text.pos, text.galley.size()),
                )),
                _ => {}
            }
        }
        let mut labels = Vec::new();
        for clipped in output.shapes {
            collect(&clipped.shape, &mut labels);
        }
        labels
    }
    fn click(ctx: &Context, state: &mut AppState, tools: &mut ToolsState, label: &str) {
        let scene = frame(ctx, state, tools, vec![]);
        let pos = scene
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("Missing {label}: {scene:?}"))
            .1
            .center();
        frame(
            ctx,
            state,
            tools,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::default(),
                },
            ],
        );
        frame(
            ctx,
            state,
            tools,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::default(),
            }],
        );
        frame(
            ctx,
            state,
            tools,
            vec![Event::PointerMoved(pos2(899.0, 1199.0))],
        );
    }

    #[test]
    fn generator_buttons_review_cancel_and_apply_as_one_undo() {
        let ctx = Context::default();
        let mut state = AppState::new();
        let mut tools = ToolsState::default();
        let original = state.document.clone();
        click(&ctx, &mut state, &mut tools, "Generar y revisar resultado");
        assert!(tools
            .draft
            .as_ref()
            .is_some_and(|draft| !draft.added.is_empty()));
        assert_eq!(state.document, original);
        click(&ctx, &mut state, &mut tools, "Cancelar borrador");
        assert!(tools.draft.is_none());
        assert_eq!(state.document, original);
        click(&ctx, &mut state, &mut tools, "Generar y revisar resultado");
        click(&ctx, &mut state, &mut tools, "Aplicar efectos");
        assert!(tools.draft.is_none());
        assert!(state.document.events.len() > original.events.len());
        assert!(state.history.undo(&mut state.document));
        assert_eq!(state.document.events, original.events);
        assert!(!state.history.can_undo());
    }
}
