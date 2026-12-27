use crate::compact::{is_compact, FitScreen};
use crate::app_state::AppState;
use crate::theme::*;
use editor_core::commands::Command;
use editor_core::document::{ChartEvent, Note, Track};
use editor_core::note_tools::{self, NoteClipboard, DIFFICULTIES, INSTRUMENTS};
use egui::{Button, Context, Id, Key, PointerButton, Pos2, Rect, Response, Stroke, Ui, Vec2};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum NoteTool {
    #[default]
    Note,
    Select,
    Effect,
    Section,
    /// Dragging moves through the song; for screens without a wheel.
    Scroll,
}

#[derive(Clone)]
pub struct NoteTools {
    pub horizontal: bool,
    pub tool: NoteTool,
    pub sustain: i64,
    pub effect_code: String,
    pub section_name: String,
    pub clipboard: NoteClipboard,
    pub drag: Option<NoteDrag>,
    pub show_generator: bool,
    pub gen_source: String,
    pub gen_instrument: String,
    pub gen_percent: [u32; 3],
    pub gen_enabled: [bool; 3],
    pub gen_overwrite: bool,
}

impl Default for NoteTools {
    fn default() -> Self {
        Self {
            horizontal: false,
            tool: NoteTool::Note,
            sustain: 0,
            effect_code: "bg.flash".into(),
            section_name: "Intro".into(),
            clipboard: NoteClipboard::default(),
            drag: None,
            show_generator: false,
            gen_source: "Expert".into(),
            gen_instrument: "Keyboard".into(),
            gen_percent: note_tools::DEFAULT_DIFFICULTY_PERCENTS,
            gen_enabled: [true; 3],
            gen_overwrite: false,
        }
    }
}

#[derive(Clone)]
pub enum DragKind {
    Move,
    Sustain { id: Uuid, from_tail: bool },
    NewHold(Note),
    Marquee,
}

#[derive(Clone)]
pub struct NoteDrag {
    pub kind: DragKind,
    pub document_id: Uuid,
    pub track_id: Uuid,
    pub original: Vec<Note>,
    pub preview: Vec<Note>,
    pub selection: HashSet<Uuid>,
    pub anchor: Pos2,
    pub pointer: Pos2,
    pub tick: i64,
    pub lane: u32,
    pub additive: bool,
}

pub fn load_tools(ctx: &Context) -> NoteTools {
    ctx.data(|d| d.get_temp(Id::new("native_note_tools")).unwrap_or_default())
}
pub fn save_tools(ctx: &Context, tools: NoteTools) {
    ctx.data_mut(|d| d.insert_temp(Id::new("native_note_tools"), tools));
}

pub fn replace_notes(state: &mut AppState, new_notes: Vec<Note>, message: &str) {
    let index = state.document.active_track_index;
    let Some(track) = state.document.tracks.get(index) else {
        return;
    };
    if track.notes == new_notes {
        return;
    }
    let old_notes = track.notes.clone();
    state.history.execute(
        Command::ReplaceNotes {
            track_index: index,
            old_notes,
            new_notes,
        },
        &mut state.document,
    );
    let surviving: HashSet<_> = state.document.tracks[index]
        .notes
        .iter()
        .map(|n| n.id)
        .collect();
    state.selected_notes.retain(|id| surviving.contains(id));
    state.set_status(message, COLOR_SUCCESS);
}

fn set_tracks(state: &mut AppState, tracks: Vec<Track>, active: usize, message: &str) {
    state.history.execute(
        Command::SetTracks {
            old_tracks: state.document.tracks.clone(),
            new_tracks: tracks,
            old_active: state.document.active_track_index,
            new_active: active,
        },
        &mut state.document,
    );
    state.selected_notes.clear();
    state.set_status(message, COLOR_SUCCESS);
}

fn choose_track(state: &mut AppState, difficulty: &str, instrument: &str) {
    if let Some(index) = state
        .document
        .tracks
        .iter()
        .position(|t| note_tools::track_matches(&t.name, difficulty, instrument))
    {
        state.document.active_track_index = index;
        state.selected_notes.clear();
    } else {
        let mut tracks = state.document.tracks.clone();
        tracks.push(Track::new(format!("{difficulty}{instrument}")));
        let active = tracks.len() - 1;
        set_tracks(state, tracks, active, "Pista creada.");
    }
}

pub fn render_note_toolbar(ui: &mut Ui, state: &mut AppState) -> bool {
    let mut tools = load_tools(ui.ctx());
    let previous_layout = tools.horizontal;
    let previous_tool = tools.tool;
    crate::compact::toolbar(ui, "note_toolbar", |ui| {
        let current = state
            .document
            .active_track()
            .map(|t| t.name.as_str())
            .unwrap_or("Ninguna")
            .to_owned();
        let (difficulty, instrument) = note_tools::track_parts(&current);
        let mut next_instrument = instrument;
        egui::ComboBox::from_id_salt("note_instrument")
            .selected_text(
                INSTRUMENTS
                    .iter()
                    .find(|(key, _)| *key == instrument)
                    .map(|(_, label)| *label)
                    .unwrap_or(instrument),
            )
            .show_ui(ui, |ui| {
                for (key, label) in INSTRUMENTS {
                    ui.selectable_value(&mut next_instrument, key, label);
                }
            });
        let mut next_difficulty = difficulty;
        egui::ComboBox::from_id_salt("note_difficulty")
            .selected_text(difficulty)
            .show_ui(ui, |ui| {
                for value in DIFFICULTIES {
                    ui.selectable_value(&mut next_difficulty, value, value);
                }
            });
        if next_difficulty != difficulty || next_instrument != instrument {
            choose_track(state, next_difficulty, next_instrument);
            tools.drag = None;
        }
        ui.menu_button("Pistas", |ui| {
            ui.label(egui::RichText::new("Pista activa").small().color(COLOR_TEXT_MUTED));
            for index in 0..state.document.tracks.len() {
                let track = &state.document.tracks[index];
                let label = format!("{} ({})", track.name, track.notes.len());
                if ui
                    .selectable_label(state.document.active_track_index == index, label)
                    .clicked()
                {
                    state.document.active_track_index = index;
                    state.selected_notes.clear();
                    tools.drag = None;
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button("+ Nueva pista libre").clicked() {
                let mut tracks = state.document.tracks.clone();
                let candidate = DIFFICULTIES
                    .iter()
                    .flat_map(|d| INSTRUMENTS.iter().map(move |(i, _)| format!("{d}{i}")))
                    .find(|name| !tracks.iter().any(|t| t.name.eq_ignore_ascii_case(name)))
                    .unwrap_or_else(|| format!("Custom_{}", tracks.len() + 1));
                tracks.push(Track::new(candidate));
                let index = tracks.len() - 1;
                set_tracks(state, tracks, index, "Nueva pista creada.");
                ui.close_menu();
            }
            if ui
                .add_enabled(
                    state.document.tracks.len() > 1,
                    egui::Button::new("Eliminar pista activa"),
                )
                .clicked()
            {
                let mut tracks = state.document.tracks.clone();
                tracks.remove(state.document.active_track_index);
                let index = state.document.active_track_index.min(tracks.len() - 1);
                set_tracks(state, tracks, index, "Pista eliminada; puedes deshacer.");
                ui.close_menu();
            }
            if ui.button("Autogenerar dificultades…").clicked() {
                tools.gen_source = difficulty.into();
                tools.gen_instrument = instrument.into();
                tools.show_generator = true;
                ui.close_menu();
            }
        });
        let count = state
            .document
            .active_track()
            .map(|t| t.notes.len())
            .unwrap_or(0);
        if state.selected_notes.is_empty() {
            ui.label(egui::RichText::new(format!("{count} notas")).color(COLOR_TEXT_MUTED));
        } else {
            ui.colored_label(
                COLOR_ACCENT_TEAL,
                format!("{} de {count} seleccionadas", state.selected_notes.len()),
            );
        }
        ui.separator();
        ui.selectable_value(&mut tools.tool,NoteTool::Note,"Notas").on_hover_text("Clic: poner / quitar. Arrastra una cabeza para sostenerla. Ctrl + clic: seleccionar.");
        let font = egui::TextStyle::Button.resolve(ui.style());
        let arrow_font = egui::FontId::monospace(font.size);
        let mut selection_label = egui::text::LayoutJob::default();
        selection_label.append("Seleccionar ", 0.0, egui::TextFormat::simple(font, COLOR_TEXT_PRIMARY));
        selection_label.append("▾", 0.0, egui::TextFormat::simple(arrow_font, COLOR_TEXT_PRIMARY));
        let selection_menu = egui::menu::menu_custom_button(
            ui,
            Button::new(selection_label).selected(tools.tool == NoteTool::Select),
            |ui| {
                if ui.button("Seleccionar con clic o recuadro").clicked() {
                    tools.tool = NoteTool::Select;
                    ui.close_menu();
                }
                render_selection_actions(ui, state);
            },
        );
        if selection_menu.response.clicked() {
            tools.tool = NoteTool::Select;
        }
        selection_menu.response.on_hover_text(
            "Arrastra las notas seleccionadas para moverlas. Shift suma a la selección.",
        );
        if is_compact(ui.ctx()) || ui.input(|i| i.has_touch_screen()) {
            ui.selectable_value(&mut tools.tool, NoteTool::Scroll, "Mover")
                .on_hover_text("Arrastra para avanzar por la canción sin tocar las notas.");
        }
        ui.selectable_value(&mut tools.tool,NoteTool::Effect,"Efecto");
        ui.selectable_value(&mut tools.tool,NoteTool::Section,"Sección");
        if tools.tool == NoteTool::Effect {
            ui.add(egui::TextEdit::singleline(&mut tools.effect_code).desired_width(150.0)).on_hover_text("Código Unity del pincel; por ejemplo bg.flash, el.pulse o bg.color=#ff0088. Clic en el lienzo para estampar.");
        } else if tools.tool == NoteTool::Section {
            egui::ComboBox::from_id_salt("note_section_preset").selected_text(&tools.section_name).show_ui(ui,|ui| {
                for section in ["Intro","Verse","Pre-Chorus","Chorus","Bridge","Solo","Outro"] { ui.selectable_value(&mut tools.section_name,section.into(),section); }
            });
            ui.add(egui::TextEdit::singleline(&mut tools.section_name).desired_width(100.0));
        }
        ui.label(egui::RichText::new("Sostener").color(COLOR_TEXT_MUTED));
        let resolution = state.document.resolution.max(1) as i64;
        let cursor_tick=state.timing.seconds_to_tick(state.audio.playhead_seconds);
        let measure_length=editor_timing::meter::position(cursor_tick,state.document.resolution,&state.document.time_signatures).ticks_per_measure;
        let presets = [(0,"Tap"),((resolution/2).max(1),"1/8"),(resolution,"1/4"),(resolution*2,"1/2"),(measure_length,"1 compás")];
        let label = presets.iter().find(|(n,_)| *n == tools.sustain).map(|(_,label)|(*label).to_owned()).unwrap_or(format!("{} ticks",tools.sustain));
        egui::ComboBox::from_id_salt("note_sustain").selected_text(label).show_ui(ui, |ui| {
            for (ticks,label) in presets { ui.selectable_value(&mut tools.sustain,ticks,label); }
        });
        ui.menu_button("Editar notas", |ui| render_note_actions(ui, state, &mut tools));
        ui.separator();
        ui.selectable_value(&mut tools.horizontal, false, "Vertical")
            .on_hover_text("Vista de autopista, como en el juego.");
        ui.selectable_value(&mut tools.horizontal, true, "Horizontal")
            .on_hover_text("Vista de piano roll, como un DAW.");
        if !tools.horizontal {
            let waveform_id = egui::Id::new(super::WAVEFORM_VISIBILITY_ID);
            let mut show_waveform = ui
                .ctx()
                .data(|data| data.get_temp::<bool>(waveform_id).unwrap_or(true));
            if ui
                .checkbox(&mut show_waveform, "Forma de onda")
                .on_hover_text("Muestra la forma de onda del audio detrás de los carriles como ayuda de edición.")
                .changed()
            {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(waveform_id, show_waveform));
            }
        }
    });
    if tools.tool != previous_tool || tools.horizontal != previous_layout {
        tools.drag = None;
    }
    let horizontal = tools.horizontal;
    save_tools(ui.ctx(), tools);
    render_generator(ui.ctx(), state);
    horizontal
}

fn render_selection_actions(ui: &mut Ui, state: &mut AppState) {
    let has_notes = state
        .document
        .active_track()
        .is_some_and(|track| !track.notes.is_empty());
    if ui
        .add_enabled(has_notes, Button::new(shortcut_label("Seleccionar todo", "Ctrl+A")))
        .clicked()
    {
        select_all(state);
        ui.close_menu();
    }
    if ui
        .add_enabled(has_selected(state), Button::new(shortcut_label("Quitar selección", "Esc")))
        .clicked()
    {
        state.selected_notes.clear();
        ui.close_menu();
    }
}

pub fn render_canvas_note_actions(ui: &mut Ui, state: &mut AppState) {
    let mut tools = load_tools(ui.ctx());
    render_note_actions(ui, state, &mut tools);
    save_tools(ui.ctx(), tools);
}

fn render_note_actions(ui: &mut Ui, state: &mut AppState, tools: &mut NoteTools) {
    let has_selection = has_selected(state);
    render_selection_actions(ui, state);
    ui.separator();
    if ui
        .add_enabled(has_selection, Button::new(shortcut_label("Copiar", "Ctrl+C")))
        .clicked()
    {
        copy_notes(state, tools);
        ui.close_menu();
    }
    if ui
        .add_enabled(has_selection, Button::new(shortcut_label("Cortar", "Ctrl+X")))
        .clicked()
    {
        copy_notes(state, tools);
        delete_selected_notes(state);
        ui.close_menu();
    }
    if ui
        .add_enabled(
            !tools.clipboard.notes.is_empty(),
            Button::new(shortcut_label("Pegar en cursor", "Ctrl+V")),
        )
        .clicked()
    {
        paste_notes(state, tools);
        ui.close_menu();
    }
    if ui
        .add_enabled(
            has_selection,
            Button::new(shortcut_label("Duplicar a continuación", "Ctrl+D")),
        )
        .clicked()
    {
        duplicate_notes(state, tools);
        ui.close_menu();
    }
    if ui
        .add_enabled(has_selection, Button::new(shortcut_label("Cuantizar selección", "Q")))
        .clicked()
    {
        quantize_selected_notes(state);
        ui.close_menu();
    }
    if ui.button("Espejo (selección o pista)").clicked() {
        mirror_notes(state, false);
        ui.close_menu();
    }
    let step = state.snap.ticks_per_step(state.document.resolution);
    for (label, lanes, ticks) in [
        ("Carril Izq.", -1, 0),
        ("Carril Der.", 1, 0),
        ("Tiempo Izq. un paso", 0, -step),
        ("Tiempo Der. un paso", 0, step),
    ] {
        if ui.add_enabled(has_selection, Button::new(label)).clicked() {
            shift_notes(state, lanes, ticks, false);
            ui.close_menu();
        }
    }
    if ui
        .add_enabled(has_selection, Button::new("Convertir selección a Tap"))
        .clicked()
    {
        set_selected_sustain(state, 0);
        ui.close_menu();
    }
    if ui
        .add_enabled(has_selection, Button::new(shortcut_label("Eliminar", "Supr")))
        .clicked()
    {
        delete_selected_notes(state);
        ui.close_menu();
    }
}

pub fn focus_context_note(state: &mut AppState, target: Option<NoteHit>) {
    if let Some(target) = target {
        if !state.selected_notes.contains(&target.id) {
            state.selected_notes = HashSet::from([target.id]);
        }
    }
}

fn has_selected(state: &AppState) -> bool {
    !state.selected_notes.is_empty()
}
fn current_notes(state: &AppState) -> Vec<Note> {
    state
        .document
        .active_track()
        .map(|t| t.notes.clone())
        .unwrap_or_default()
}
fn select_all(state: &mut AppState) {
    state.selected_notes = current_notes(state).iter().map(|n| n.id).collect();
}
fn copy_notes(state: &mut AppState, tools: &mut NoteTools) {
    if !has_selected(state) {
        return;
    }
    tools.clipboard = NoteClipboard::copy(
        &current_notes(state),
        &state.selected_notes,
        state.document.resolution,
    );
    state.set_status(
        format!("{} notas copiadas.", tools.clipboard.notes.len()),
        COLOR_ACCENT_TEAL,
    );
}
fn paste_notes(state: &mut AppState, tools: &NoteTools) {
    if tools.clipboard.notes.is_empty() {
        return;
    }
    let tick = state.snap.snap(
        state.timing.seconds_to_tick(state.audio.playhead_seconds),
        state.document.resolution,
    );
    let (notes, ids) =
        tools
            .clipboard
            .paste(&current_notes(state), tick, state.document.resolution);
    replace_notes(state, notes, "Notas pegadas en el cursor.");
    state.selected_notes = ids;
    state
        .audio
        .seek(state.timing.tick_to_seconds(tick).max(0.0));
}
fn duplicate_notes(state: &mut AppState, tools: &mut NoteTools) {
    let notes = current_notes(state);
    let Some(first) = notes
        .iter()
        .filter(|n| state.selected_notes.contains(&n.id))
        .map(|n| n.tick)
        .min()
    else {
        return;
    };
    copy_notes(state, tools);
    let step = state.snap.ticks_per_step(state.document.resolution).max(1);
    let end = first.max(0).saturating_add(tools.clipboard.span.max(1));
    let tick = end.saturating_add((step - end % step) % step);
    let (notes, ids) = tools
        .clipboard
        .paste(&notes, tick, state.document.resolution);
    replace_notes(state, notes, "Patrón duplicado a continuación.");
    state.selected_notes = ids;
    state
        .audio
        .seek(state.timing.tick_to_seconds(tick).max(0.0));
}
pub fn delete_selected_notes(state: &mut AppState) {
    if state.selected_notes.is_empty() {
        return;
    }
    let notes = current_notes(state)
        .into_iter()
        .filter(|n| !state.selected_notes.contains(&n.id))
        .collect();
    replace_notes(state, notes, "Notas eliminadas.");
    state.selected_notes.clear();
}
pub fn quantize_selected_notes(state: &mut AppState) {
    if state.selected_notes.is_empty() {
        return;
    }
    let notes = note_tools::transform(&current_notes(state), &state.selected_notes, false, |n| {
        n.tick = state.snap.snap(n.tick, state.document.resolution)
    });
    replace_notes(state, notes, "Notas cuantizadas.");
}
fn shift_notes(state: &mut AppState, lanes: i32, ticks: i64, all: bool) {
    if !all && !has_selected(state) {
        return;
    }
    let notes = current_notes(state);
    let selection = if all {
        notes.iter().map(|note| note.id).collect()
    } else {
        state.selected_notes.clone()
    };
    let notes = note_tools::move_group(&notes, &selection, ticks, lanes);
    replace_notes(state, notes, "Notas desplazadas.");
}
fn mirror_notes(state: &mut AppState, all: bool) {
    let notes = note_tools::transform(&current_notes(state), &state.selected_notes, all, |n| {
        n.lane = 4 - note_tools::playable_lane(n.lane)
    });
    replace_notes(state, notes, "Carriles invertidos.");
}

pub fn handle_note_shortcuts(ctx: &Context, state: &mut AppState) {
    if ctx.wants_keyboard_input() || state.has_open_modal() {
        return;
    }
    let mut tools = load_tools(ctx);
    if tools.show_generator {
        return;
    }
    let modifiers = ctx.input(|i| i.modifiers);
    let pressed = |key| ctx.input(|i| i.key_pressed(key));
    let command = modifiers.command || modifiers.ctrl;
    if command {
        if pressed(Key::A) {
            select_all(state);
        }
        if pressed(Key::C) {
            copy_notes(state, &mut tools);
        }
        if pressed(Key::X) {
            copy_notes(state, &mut tools);
            delete_selected_notes(state);
        }
        if pressed(Key::V) {
            paste_notes(state, &tools);
        }
        if pressed(Key::D) {
            duplicate_notes(state, &mut tools);
        }
    } else {
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            delete_selected_notes(state);
        }
        if pressed(Key::Escape) {
            state.selected_notes.clear();
            tools.drag = None;
        }
        if pressed(Key::Q) {
            quantize_selected_notes(state);
        }
        let step = state.snap.ticks_per_step(state.document.resolution);
        for (key, direction) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
            if pressed(key) {
                if modifiers.shift {
                    shift_notes(state, 0, direction as i64 * step, modifiers.alt);
                } else {
                    shift_notes(state, direction, 0, modifiers.alt);
                }
            }
        }
        for (key, direction) in [(Key::ArrowUp, 1), (Key::ArrowDown, -1)] {
            if pressed(key) {
                let tick = state
                    .timing
                    .seconds_to_tick(state.audio.playhead_seconds)
                    .saturating_add(direction * step)
                    .max(0);
                state
                    .audio
                    .seek(state.timing.tick_to_seconds(tick).max(0.0));
            }
        }
        if !modifiers.alt {
            let at = state.snap.snap(
                state.timing.seconds_to_tick(state.audio.playhead_seconds),
                state.document.resolution,
            );
            for (lane, number, letter) in [
                (0, Key::Num1, Key::A),
                (1, Key::Num2, Key::S),
                (2, Key::Num3, Key::D),
                (3, Key::Num4, Key::F),
                (4, Key::Num5, Key::G),
            ] {
                if pressed(number) || pressed(letter) {
                    toggle_placement(state, at, lane, tools.sustain);
                }
            }
            for (key, lane) in [(Key::J, 2), (Key::K, 3), (Key::L, 4)] {
                if pressed(key) {
                    toggle_placement(state, at, lane, tools.sustain);
                }
            }
        }
    }
    save_tools(ctx, tools);
}

pub fn toggle_placement(state: &mut AppState, tick: i64, lane: u32, sustain: i64) {
    let mut notes = current_notes(state);
    if let Some(index) = notes
        .iter()
        .position(|n| n.tick == tick && note_tools::playable_lane(n.lane) == lane)
    {
        notes.remove(index);
        replace_notes(state, notes, "Nota eliminada.");
    } else {
        let mut note = Note::new_tap(tick.max(0), lane.min(4));
        note.length = sustain.max(0);
        let id = note.id;
        notes.push(note);
        notes.sort_by_key(|n| (n.tick, n.lane));
        replace_notes(state, notes, "Nota creada.");
        state.selected_notes = HashSet::from([id]);
    }
}

pub fn stamp_event(state: &mut AppState, tick: i64, name: &str) {
    edit_stamped_event(state, tick, name, true);
}

pub fn add_stamped_event(state: &mut AppState, tick: i64, name: &str) {
    edit_stamped_event(state, tick, name, false);
}

fn edit_stamped_event(state: &mut AppState, tick: i64, name: &str, toggle: bool) {
    let tick = tick.max(0);
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let existing = state
        .document
        .events
        .iter()
        .find(|e| e.tick == tick && e.event_name == name)
        .cloned();
    let command = if let Some(event) = existing {
        if !toggle {
            return;
        }
        state.selected_events.remove(&event.id);
        Command::DeleteEvents {
            events: vec![event],
        }
    } else {
        Command::AddEvents {
            events: vec![ChartEvent::new(tick, name)],
        }
    };
    state.history.execute(command, &mut state.document);
    state.set_status(format!("Evento actualizado: {name}"), COLOR_ACCENT_TEAL);
}

fn render_generator(ctx: &Context, state: &mut AppState) {
    let mut tools = load_tools(ctx);
    if !tools.show_generator {
        return;
    }
    let mut open = true;
    egui::Window::new("Autogenerar dificultades")
        .id(Id::new("difficulty_generator"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fit(ctx).show(ctx, |ui| {
            ui.label(
                "Conserva el porcentaje indicado del total de notas de origen en todos los carriles.",
            );
            egui::ComboBox::from_id_salt("generate_instrument")
                .selected_text(&tools.gen_instrument)
                .show_ui(ui, |ui| {
                    for (key, label) in INSTRUMENTS {
                        ui.selectable_value(&mut tools.gen_instrument, key.into(), label);
                    }
                });
            egui::ComboBox::from_id_salt("generate_source")
                .selected_text(&tools.gen_source)
                .show_ui(ui, |ui| {
                    for diff in DIFFICULTIES {
                        ui.selectable_value(&mut tools.gen_source, diff.into(), diff);
                    }
                });
            let source = state
                .document
                .tracks
                .iter()
                .find(|t| {
                    note_tools::track_matches(&t.name, &tools.gen_source, &tools.gen_instrument)
                        && !t.notes.is_empty()
                })
                .cloned();
            let source_count = source.as_ref().map(|t| t.notes.len()).unwrap_or(0);
            ui.label(format!("{source_count} notas de origen"));
            for (index, diff) in ["Hard", "Medium", "Easy"].iter().enumerate() {
                ui.add_enabled_ui(*diff != tools.gen_source, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut tools.gen_enabled[index], *diff);
                        ui.add(
                            egui::Slider::new(&mut tools.gen_percent[index], 0..=100)
                                .suffix("% del total"),
                        );
                        if source_count > 0 {
                            let pct = tools.gen_percent[index] as usize;
                            let preview_count = if pct == 0 {
                                0
                            } else if pct >= 100 {
                                source_count
                            } else {
                                ((source_count * pct + 50) / 100).clamp(1, source_count)
                            };
                            ui.small(format!("({preview_count} notas)"));
                        }
                    });
                });
            }
            ui.checkbox(
                &mut tools.gen_overwrite,
                "Reemplazar pistas de destino existentes",
            );
            ui.small(
                "Por defecto: Hard 75%, Medium 50%, Easy 20% sin restringir carriles. Se puede deshacer.",
            );
            if ui
                .add_enabled(source.is_some(), egui::Button::new("Generar dificultades"))
                .clicked()
            {
                let source = source.unwrap();
                let mut tracks = state.document.tracks.clone();
                let mut generated = Vec::new();
                for (index, diff) in ["Hard", "Medium", "Easy"].iter().enumerate() {
                    if !tools.gen_enabled[index] || *diff == tools.gen_source {
                        continue;
                    }
                    let target = tracks.iter().position(|t| {
                        note_tools::track_matches(&t.name, diff, &tools.gen_instrument)
                    });
                    if target.is_some_and(|i| !tools.gen_overwrite && !tracks[i].notes.is_empty()) {
                        continue;
                    }
                    let mut track = Track::new(format!("{diff}{}", tools.gen_instrument));
                    track.notes = note_tools::generate_difficulty(
                        &source.notes,
                        diff,
                        tools.gen_percent[index],
                        state.document.resolution,
                    );
                    track.star_power_phrases = source
                        .star_power_phrases
                        .iter()
                        .cloned()
                        .map(|mut phrase| {
                            phrase.id = Uuid::new_v4();
                            phrase
                        })
                        .collect();
                    generated.push(format!("{diff}: {}", track.notes.len()));
                    if let Some(index) = target {
                        track.id = tracks[index].id;
                        tracks[index] = track;
                    } else {
                        tracks.push(track);
                    }
                }
                if generated.is_empty() {
                    state.set_status(
                        "No se modificaron pistas. Activa destinos o permite reemplazarlos.",
                        COLOR_WARNING,
                    );
                } else {
                    set_tracks(
                        state,
                        tracks,
                        state.document.active_track_index,
                        &format!("Generadas: {}", generated.join(", ")),
                    );
                    tools.show_generator = false;
                }
            }
        });
    tools.show_generator &= open;
    save_tools(ctx, tools);
}

#[derive(Clone)]
struct NoteDraft {
    base: Note,
    draft: Note,
}

fn set_selected_sustain(state: &mut AppState, length: i64) {
    if !has_selected(state) {
        return;
    }
    let new = note_tools::transform(
        &current_notes(state),
        &state.selected_notes,
        false,
        |note| {
            note.length = length.min(i64::MAX - note.tick.max(0));
        },
    );
    let message = if length == 0 {
        "Selección convertida a tap."
    } else {
        "Selección convertida a hold."
    };
    replace_notes(state, new, message);
}

pub fn render_notes_inspector(ui: &mut Ui, state: &mut AppState) {
    ui.heading("Inspector de Notas");
    ui.separator();
    if state.selected_notes.is_empty() {
        ui.colored_label(
            COLOR_TEXT_MUTED,
            "Selecciona una nota para editar sus propiedades.",
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(if crate::studio::WEB {
                "Toca para poner o quitar una nota; arrastra para crear un hold. Mantén pulsado para abrir el menú de edición. Usa dos dedos para moverte y hacer zoom."
            } else {
                "Clic pone o quita una nota; arrastra para crear un hold. Clic derecho abre el menú de edición."
            })
            .color(COLOR_TEXT_MUTED),
        );
        if !crate::studio::WEB && ui.link("Ver atajos de teclado").clicked() {
            state.studio.help_open = true;
        }
        return;
    }
    ui.label(format!(
        "{} notas seleccionadas",
        state.selected_notes.len()
    ));
    let notes = current_notes(state);
    let Some(note) = notes
        .iter()
        .filter(|n| state.selected_notes.contains(&n.id))
        .min_by_key(|n| (n.tick, n.lane))
    else {
        return;
    };
    // Drafts avoid an undo entry for every numeric drag frame.
    let id = Id::new(("note_inspector_draft", state.document.id, note.id));
    let saved = ui.ctx().data(|d| d.get_temp::<NoteDraft>(id));
    let mut draft = saved
        .filter(|saved| saved.base == *note)
        .map(|saved| saved.draft)
        .unwrap_or_else(|| note.clone());
    ui.horizontal(|ui| {
        ui.label("Tick:");
        ui.add(
            egui::DragValue::new(&mut draft.tick)
                .range(0..=i64::MAX)
                .speed(1.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Carril:");
        let mut lane = note_tools::playable_lane(draft.lane);
        if ui
            .add(egui::DragValue::new(&mut lane).range(0..=4))
            .changed()
        {
            draft.lane = lane;
        }
    });
    ui.horizontal(|ui| {
        ui.label("Longitud (ticks):");
        ui.add(
            egui::DragValue::new(&mut draft.length)
                .range(0..=i64::MAX - draft.tick.max(0))
                .speed(1.0),
        );
    });
    if ui.button("Aplicar a esta nota").clicked() {
        let mut new = notes.clone();
        if let Some(target) = new.iter_mut().find(|n| n.id == draft.id) {
            *target = draft.clone();
        }
        replace_notes(
            state,
            note_tools::deduplicate(new),
            "Propiedades de nota actualizadas.",
        );
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            id,
            NoteDraft {
                base: note.clone(),
                draft,
            },
        )
    });
    ui.label(format!(
        "Tiempo: {:.3} s",
        state.timing.tick_to_seconds(note.tick)
    ));
    if note.is_hold() {
        ui.label(format!(
            "Hold: {:.3} s",
            state
                .timing
                .hold_duration_unity_compat(note.tick, note.length)
        ));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Convertir selección a Hold").clicked() {
            let preset = load_tools(ui.ctx()).sustain;
            let length = if preset > 0 {
                preset
            } else {
                state.document.resolution.max(1) as i64
            };
            set_selected_sustain(state, length);
        }
        if ui.button("Convertir selección a Tap").clicked() {
            set_selected_sustain(state, 0);
        }
        if ui.button(if crate::studio::WEB { "Eliminar" } else { "Eliminar (Supr)" }).clicked() {
            delete_selected_notes(state);
        }
    });
}

#[derive(Clone, Copy)]
pub struct NoteHit {
    pub id: Uuid,
    pub tail: bool,
}

/// Phones have no keyboard, so the web version leaves the shortcut out.
fn shortcut_label(name: &str, keys: &str) -> String {
    if crate::studio::WEB {
        name.into()
    } else {
        format!("{name}  {keys}")
    }
}

pub fn canvas_pointer_blocked(response: &Response) -> bool {
    let id = response.id.with("dismissed_menu_press");
    let menu_open = response.context_menu_opened();
    let primary_down = response.ctx.input(|input| input.pointer.primary_down());
    let dismissing = menu_open && primary_down && response.is_pointer_button_down_on();
    let dismissed = response.ctx.data_mut(|data| {
        let blocked = dismissing || data.get_temp::<bool>(id).unwrap_or(false);
        if blocked && primary_down {
            data.insert_temp(id, true);
        } else {
            data.remove::<bool>(id);
        }
        blocked
    });
    menu_open || dismissed
}

/// Fingers replace the wheel: two of them move through the song and zoom, and
/// one is enough beside the lanes or with the scrolling tool. Returns how far
/// the canvas was dragged; the notes must not react to that drag.
pub fn touch_navigation(
    ui: &Ui,
    state: &mut AppState,
    response: &Response,
    in_lanes: impl Fn(Pos2) -> bool,
) -> Option<Vec2> {
    let id = response.id.with("touch_navigation");
    let mut tools = load_tools(ui.ctx());
    let (gesture, touch, down, origin, delta) = ui.input(|i| {
        (
            i.multi_touch(),
            i.has_touch_screen(),
            i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.delta(),
        )
    });
    // A finger left over from a gesture must not start editing.
    let mut active = ui.ctx().data(|data| data.get_temp::<bool>(id)).unwrap_or(false)
        || crate::compact::LongPress::just_used(ui.ctx());
    let mut movement = Vec2::ZERO;
    if let Some(gesture) = gesture.filter(|gesture| response.rect.contains(gesture.start_pos)) {
        active = true;
        movement = gesture.translation_delta;
        state.pixels_per_second = (state.pixels_per_second * gesture.zoom_delta).clamp(2.0, 500.0);
    } else if response.dragged_by(PointerButton::Primary)
        && (tools.tool == NoteTool::Scroll
            || touch && origin.is_some_and(|origin| !in_lanes(origin)))
    {
        active = true;
        movement = delta;
    }
    // The release still belongs to the gesture, so this clears one frame later.
    ui.ctx().data_mut(|data| data.insert_temp(id, active && down));
    if active && tools.drag.take().is_some() {
        save_tools(ui.ctx(), tools);
    }
    active.then_some(movement)
}

/// One interaction implementation for the Unity-shaped vertical canvas and DAW.
/// Changes are previewed during drag and committed as one undoable command.
/// `point` uses the hold's starting tick when mapping a sustain endpoint.
pub fn interact_notes(
    ui: &Ui,
    state: &mut AppState,
    response: &Response,
    hit: impl Fn(Pos2) -> Option<NoteHit>,
    point: impl Fn(Pos2, Option<i64>) -> (i64, u32),
    in_lanes: impl Fn(Pos2) -> bool,
    note_point: impl Fn(&Note) -> Pos2,
) {
    let mut tools = load_tools(ui.ctx());
    let Some(track) = state.document.active_track() else {
        return;
    };
    let track_id = track.id;
    let released = response.drag_stopped_by(PointerButton::Primary);
    if tools.drag.as_ref().is_some_and(|drag| {
        drag.document_id != state.document.id
            || drag.track_id != track_id
            || track.notes != drag.original
            || !(released || response.dragged_by(PointerButton::Primary))
    }) {
        tools.drag = None;
    }
    if response.hovered() {
        ui.input(|i| {
            if i.raw_scroll_delta.y != 0.0 {
                if i.modifiers.ctrl {
                    state.pixels_per_second =
                        (state.pixels_per_second + i.raw_scroll_delta.y * 0.5).clamp(60.0, 450.0);
                } else {
                    state.audio.seek(
                        (state.audio.playhead_seconds - i.raw_scroll_delta.y * 0.003).max(0.0),
                    );
                }
            }
        });
    }
    if tools.tool == NoteTool::Scroll {
        save_tools(ui.ctx(), tools);
        return;
    }
    if tools.tool == NoteTool::Effect || tools.tool == NoteTool::Section {
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos().filter(|pos| in_lanes(*pos)) {
                let (tick, _) = point(pos, None);
                let name = if tools.tool == NoteTool::Effect {
                    tools.effect_code.clone()
                } else {
                    format!("section {}", tools.section_name.trim())
                };
                stamp_event(state, tick, &name);
            }
        }
        save_tools(ui.ctx(), tools);
        return;
    }
    let additive = ui.input(|i| i.modifiers.shift || i.modifiers.ctrl || i.modifiers.command);
    if response.drag_started_by(PointerButton::Primary) {
        if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
            if in_lanes(origin) {
                let (tick, lane) = point(origin, None);
                let target = hit(origin);
                let kind = if let Some(target) = target {
                    if !additive && (target.tail || tools.tool == NoteTool::Note) {
                        DragKind::Sustain {
                            id: target.id,
                            from_tail: target.tail,
                        }
                    } else {
                        if !state.selected_notes.contains(&target.id) {
                            if !additive {
                                state.selected_notes.clear();
                            }
                            state.selected_notes.insert(target.id);
                        }
                        DragKind::Move
                    }
                } else if additive || tools.tool == NoteTool::Select {
                    DragKind::Marquee
                } else {
                    DragKind::NewHold(Note::new_tap(tick, lane))
                };
                let original = current_notes(state);
                tools.drag = Some(NoteDrag {
                    kind,
                    document_id: state.document.id,
                    track_id,
                    preview: original.clone(),
                    original,
                    selection: state.selected_notes.clone(),
                    anchor: origin,
                    pointer: origin,
                    tick,
                    lane,
                    additive,
                });
            }
        }
    }
    if let Some(drag) = tools.drag.as_mut() {
        if let Some(pointer) = response.interact_pointer_pos() {
            drag.pointer = pointer;
            match &drag.kind {
                DragKind::Move => {
                    let (tick, lane) = point(pointer, None);
                    drag.preview = note_tools::move_group(
                        &drag.original,
                        &drag.selection,
                        tick.saturating_sub(drag.tick),
                        lane as i32 - drag.lane as i32,
                    );
                }
                DragKind::Sustain { id, from_tail } => {
                    drag.preview = drag.original.clone();
                    if let Some(note) = drag.preview.iter_mut().find(|n| n.id == *id) {
                        let (tick, _) = point(pointer, Some(note.tick));
                        let length = if *from_tail {
                            let (anchor_tick, _) = point(drag.anchor, Some(note.tick));
                            note.length.saturating_add(tick.saturating_sub(anchor_tick))
                        } else {
                            tick.saturating_sub(note.tick)
                        };
                        note.length = length.clamp(0, i64::MAX - note.tick.max(0));
                    }
                }
                DragKind::NewHold(source) => {
                    let mut note = source.clone();
                    let (tick, _) = point(pointer, Some(note.tick));
                    note.length = tick.saturating_sub(note.tick).max(0);
                    drag.preview = drag
                        .original
                        .iter()
                        .filter(|n| n.tick != note.tick || n.lane != note.lane)
                        .cloned()
                        .collect();
                    drag.preview.push(note);
                    drag.preview.sort_by_key(|n| (n.tick, n.lane));
                }
                DragKind::Marquee => {
                    let area = Rect::from_two_pos(drag.anchor, pointer);
                    state.selected_notes = if drag.additive {
                        drag.selection.clone()
                    } else {
                        HashSet::new()
                    };
                    state.selected_notes.extend(
                        drag.original
                            .iter()
                            .filter(|n| area.contains(note_point(n)))
                            .map(|n| n.id),
                    );
                    let selection_painter = ui
                        .painter()
                        .with_clip_rect(response.rect.intersect(ui.clip_rect()));
                    selection_painter.rect_filled(
                        area,
                        0.0,
                        COLOR_ACCENT_TEAL.linear_multiply(0.12),
                    );
                    selection_painter.rect_stroke(
                        area,
                        0.0,
                        Stroke::new(1.0_f32, COLOR_ACCENT_TEAL),
                    );
                }
            }
        }
    }
    if released {
        if let Some(drag) = tools.drag.take() {
            match drag.kind {
                DragKind::Marquee => {}
                DragKind::NewHold(note) => {
                    replace_notes(state, drag.preview, "Hold creado.");
                    state.selected_notes = HashSet::from([note.id]);
                }
                _ => replace_notes(state, drag.preview, "Notas actualizadas."),
            }
        }
    } else if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            if in_lanes(pos) {
                let (tick, lane) = point(pos, None);
                if let Some(target) = hit(pos) {
                    if tools.tool == NoteTool::Select || additive {
                        // Without a keyboard, each tap adds or removes a note.
                        let additive = additive || ui.input(|i| i.has_touch_screen());
                        if !additive {
                            state.selected_notes.clear();
                        }
                        if !state.selected_notes.insert(target.id) && additive {
                            state.selected_notes.remove(&target.id);
                        }
                    } else if target.tail {
                        state.selected_notes = HashSet::from([target.id]);
                    } else {
                        let mut notes = current_notes(state);
                        notes.retain(|n| n.id != target.id);
                        replace_notes(state, notes, "Nota eliminada.");
                    }
                } else if !additive && tools.tool == NoteTool::Select {
                    state.selected_notes.clear();
                } else if !additive {
                    toggle_placement(state, tick, lane, tools.sustain);
                }
            }
        }
    }
    save_tools(ui.ctx(), tools);
}

pub fn displayed_notes(ctx: &Context, state: &AppState) -> Vec<Note> {
    let tools = load_tools(ctx);
    if let Some(drag) = tools.drag {
        if state.document.active_track().is_some_and(|t| {
            state.document.id == drag.document_id
                && t.id == drag.track_id
                && t.notes == drag.original
        }) {
            return drag.preview;
        }
    }
    current_notes(state)
}

pub fn grid_marks(
    state: &AppState,
    start: i64,
    end: i64,
    step: i64,
) -> Vec<(i64, editor_timing::meter::MeterPosition)> {
    use std::collections::BTreeSet;
    let step = step.max(1);
    let mut ticks = BTreeSet::new();
    let mut tick = (start.max(0) / step) * step;
    for _ in 0..20000 {
        if tick > end {
            break;
        }
        ticks.insert(tick);
        let next = tick.saturating_add(step);
        if next == tick {
            break;
        }
        tick = next;
    }
    let at = editor_timing::meter::position(
        start,
        state.document.resolution,
        &state.document.time_signatures,
    );
    let mut beat = at.measure_start + (at.beat - 1) * at.ticks_per_beat;
    for _ in 0..20000 {
        if beat > end {
            break;
        }
        ticks.insert(beat);
        let at = editor_timing::meter::position(
            beat,
            state.document.resolution,
            &state.document.time_signatures,
        );
        let next_signature = state
            .document
            .time_signatures
            .iter()
            .filter(|s| s.tick > beat)
            .map(|s| s.tick)
            .min()
            .unwrap_or(i64::MAX);
        let next = beat.saturating_add(at.ticks_per_beat).min(next_signature);
        if next <= beat {
            break;
        }
        beat = next;
    }
    ticks
        .into_iter()
        .filter(|tick| *tick >= start.max(0) && *tick <= end)
        .map(|tick| {
            (
                tick,
                editor_timing::meter::position(
                    tick,
                    state.document.resolution,
                    &state.document.time_signatures,
                ),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Event, Modifiers, PointerButton, RawInput};

    fn frame(ctx: &Context, state: &mut AppState, time: f64, events: Vec<Event>, target: Uuid) {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, _) =
                        ui.allocate_painter(vec2(350.0, 350.0), egui::Sense::click_and_drag());
                    interact_notes(
                        ui,
                        state,
                        &response,
                        |pos| {
                            if Rect::from_center_size(pos2(40.0, 75.0), vec2(20.0, 20.0))
                                .contains(pos)
                            {
                                Some(NoteHit {
                                    id: target,
                                    tail: false,
                                })
                            } else {
                                None
                            }
                        },
                        |pos, _hold_start| {
                            (
                                pos.x.round().max(0.0) as i64,
                                ((pos.y / 50.0) as u32).min(4),
                            )
                        },
                        |pos| response.rect.contains(pos),
                        |note| pos2(note.tick as f32, (note.lane as f32 + 0.5) * 50.0),
                    );
                });
            },
        );
    }

    #[test]
    fn group_drag_is_previewed_then_one_undo_restores_the_entire_phrase() {
        let ctx = Context::default();
        let mut state = AppState::new();
        state.document.active_track_mut().unwrap().notes = vec![
            Note::new_tap(40, 1),
            Note::new_hold(80, 2, 30),
            Note::new_tap(160, 4),
        ];
        let original = state.document.active_track().unwrap().notes.clone();
        let first = original[0].id;
        state.selected_notes = HashSet::from([first, original[1].id]);
        let mut tools = load_tools(&ctx);
        tools.tool = NoteTool::Select;
        save_tools(&ctx, tools);
        frame(&ctx, &mut state, 0.0, vec![], first);
        frame(
            &ctx,
            &mut state,
            0.1,
            vec![
                Event::PointerMoved(pos2(40.0, 75.0)),
                Event::PointerButton {
                    pos: pos2(40.0, 75.0),
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            first,
        );
        frame(
            &ctx,
            &mut state,
            0.2,
            vec![Event::PointerMoved(pos2(80.0, 125.0))],
            first,
        );
        assert_eq!(
            state.document.active_track().unwrap().notes,
            original,
            "drag must not mutate until release"
        );
        frame(
            &ctx,
            &mut state,
            0.3,
            vec![Event::PointerButton {
                pos: pos2(80.0, 125.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            first,
        );
        let edited = &state.document.active_track().unwrap().notes;
        assert_eq!(
            edited
                .iter()
                .map(|n| (n.tick, n.lane, n.length))
                .collect::<Vec<_>>(),
            vec![(80, 2, 0), (120, 3, 30), (160, 4, 0)]
        );
        assert!(state.history.undo(&mut state.document));
        assert_eq!(state.document.active_track().unwrap().notes, original);
        assert!(
            !state.history.can_undo(),
            "a gesture must create exactly one history entry"
        );
    }

    #[test]
    fn duplicate_and_paste_are_reversible_and_keep_sustains() {
        let mut state = AppState::new();
        let original = vec![Note::new_hold(0, 0, 384), Note::new_tap(192, 1)];
        state.document.active_track_mut().unwrap().notes = original.clone();
        state.selected_notes = original.iter().map(|n| n.id).collect();
        let mut tools = NoteTools::default();
        duplicate_notes(&mut state, &mut tools);
        assert_eq!(
            state
                .document
                .active_track()
                .unwrap()
                .notes
                .iter()
                .map(|n| (n.tick, n.lane, n.length))
                .collect::<Vec<_>>(),
            vec![(0, 0, 384), (192, 1, 0), (384, 0, 384), (576, 1, 0)]
        );
        state.history.undo(&mut state.document);
        assert_eq!(state.document.active_track().unwrap().notes, original);
        state.audio.playhead_seconds = 0.0;
        paste_notes(&mut state, &tools);
        assert!(state
            .document
            .active_track()
            .unwrap()
            .notes
            .iter()
            .all(|n| !original.iter().any(|o| o.id == n.id)));
        state.history.undo(&mut state.document);
        assert_eq!(state.document.active_track().unwrap().notes, original);
    }

    #[test]
    fn duplicate_starts_after_an_off_grid_sustain() {
        let mut state = AppState::new();
        let hold = Note::new_hold(90, 2, 192);
        state.document.active_track_mut().unwrap().notes = vec![hold.clone()];
        state.selected_notes.insert(hold.id);
        duplicate_notes(&mut state, &mut NoteTools::default());
        let notes = &state.document.active_track().unwrap().notes;
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0], hold);
        assert_eq!((notes[1].tick, notes[1].length), (384, 192));
    }

    #[test]
    fn keyboard_nudges_require_a_selection_and_preserve_spacing_at_the_start() {
        let mut state = AppState::new();
        let notes = vec![Note::new_tap(48, 7), Note::new_tap(96, 1)];
        state.document.active_track_mut().unwrap().notes = notes.clone();
        shift_notes(&mut state, 0, -192, false);
        assert_eq!(state.document.active_track().unwrap().notes, notes);
        assert!(!state.history.can_undo());
        state.selected_notes = notes.iter().map(|note| note.id).collect();
        shift_notes(&mut state, 0, -192, false);
        let shifted = &state.document.active_track().unwrap().notes;
        assert_eq!((shifted[0].tick, shifted[0].lane), (0, 7));
        assert_eq!((shifted[1].tick, shifted[1].lane), (48, 1));
    }

    #[test]
    fn native_grid_includes_signature_changes_between_snap_points() {
        let mut state = AppState::new();
        state.document.time_signatures = vec![
            editor_core::document::TimeSignatureChange {
                tick: 0,
                numerator: 4,
                denominator_power: 2,
            },
            editor_core::document::TimeSignatureChange {
                tick: 288,
                numerator: 3,
                denominator_power: 2,
            },
        ];
        let marks = grid_marks(&state, 0, 1000, 192);
        let (_, position) = marks
            .iter()
            .find(|(tick, _)| *tick == 288)
            .expect("mid-beat signature needs a bar line");
        assert_eq!(
            (position.measure, position.beat, position.measure_start),
            (2, 1, 288)
        );
    }
}
