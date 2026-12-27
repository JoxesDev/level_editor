use crate::compact::{is_compact, pane, FitScreen};
use crate::app_state::AppState;
use crate::theme::*;
use editor_core::commands::Command;
use editor_core::document::{LyricPosition, LyricsDocument, LyricsLine, LyricsWord};
use editor_lyrics::edit::{
    line_end, merge_next_line, merge_next_word, move_line, rebuild_line_text, set_line_end,
    split_line, split_word, LyricsTrack,
};
use editor_lyrics::import::{import_or_plain_lyrics, import_yaml_lyrics, SyncMode};
use editor_lyrics::transcription::TranscriptionOptions;
use editor_lyrics::{distribute_words_across_line, export_enhanced_lrc, export_lrc, export_yrc};
use egui::{vec2, Align2, Color32, Pos2, Rect, Stroke, Ui};
use crate::file_dialog;
use std::{path::PathBuf, sync::Arc};

#[path = "lyric_position_drag.rs"]
mod lyric_position_drag;
pub(crate) use lyric_position_drag::{cancel_preview_word_drag, preview_document_with_word_drag};

type TranscriptionResult = Result<Vec<LyricsLine>, String>;

const VOICE_FILE: &str = "sans_voice";
const LYRICS_FILE: &str = "lyrics_file";
const AI_AUDIO: &str = "transcription_audio";

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct TranscriptionJob(Arc<std::sync::Mutex<Option<TranscriptionResult>>>);

#[cfg(not(target_arch = "wasm32"))]
impl TranscriptionJob {
    fn start(ctx: &egui::Context, path: PathBuf, options: TranscriptionOptions) -> Result<Self, String> {
        let job = Self(Arc::default());
        let output = Arc::clone(&job.0);
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = editor_lyrics::transcription::transcribe_file(&path, options);
            if let Ok(mut slot) = output.lock() {
                *slot = Some(result);
            }
            context.request_repaint();
        });
        Ok(job)
    }

    fn poll(&self) -> Option<TranscriptionResult> {
        self.0.lock().ok()?.take()
    }
}

/// Deepgram does not answer to other pages, so the request goes through a
/// rewrite of this site (see `vercel.json`).
#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
struct TranscriptionJob(Arc<editor_platform::web::Job>);

#[cfg(target_arch = "wasm32")]
impl TranscriptionJob {
    fn start(_: &egui::Context, path: PathBuf, options: TranscriptionOptions) -> Result<Self, String> {
        let (request, headers) = options.browser_request()?;
        let url = format!("/api/deepgram{request}");
        let job = editor_platform::web::Job::upload(&url, &headers, &path)?;
        Ok(Self(Arc::new(job)))
    }

    fn poll(&self) -> Option<TranscriptionResult> {
        Some(self.0.poll()?.and_then(|reply| {
            let (status, body) = reply.text.split_once('\n').unwrap_or_default();
            editor_lyrics::transcription::read_response(status.parse().unwrap_or(0), body)
        }))
    }
}

#[derive(Clone)]
struct TimelineDrag {
    original: LyricsDocument,
    preview: LyricsDocument,
    line: usize,
    word: Option<usize>,
    resize: bool,
    delta_x: f32,
}

#[derive(Clone)]
struct LyricsUi {
    document: Option<uuid::Uuid>,
    track: LyricsTrack,
    raw: String,
    mode: SyncMode,
    append: bool,
    zoom: f32,
    scroll: f32,
    follow: bool,
    offset: f32,
    split_character: usize,
    drag: Option<TimelineDrag>,
    pending_before: Option<LyricsDocument>,
    show_bulk_editor: bool,
    confirm_clear: bool,
    native_preview_attempted: bool,
    native_preview_focus: bool,
    native_preview_height_percent: u8,
    ai_key: String,
    ai_model: String,
    ai_language: String,
    ai_audio: Option<PathBuf>,
    ai_job: Option<TranscriptionJob>,
    ai_result: Option<TranscriptionResult>,
    ai_document: Option<uuid::Uuid>,
}

impl Default for LyricsUi {
    fn default() -> Self {
        Self {
            document: None,
            track: LyricsTrack::Main,
            raw: String::new(),
            mode: SyncMode::Words,
            append: false,
            zoom: 110.0,
            scroll: 0.0,
            follow: true,
            offset: 0.0,
            split_character: 1,
            drag: None,
            pending_before: None,
            show_bulk_editor: false,
            confirm_clear: false,
            native_preview_attempted: false,
            native_preview_focus: true,
            native_preview_height_percent: 43,
            ai_key: std::env::var("MUSICGAME_DEEPGRAM_API_KEY").unwrap_or_default(),
            ai_model: "nova-2".into(),
            ai_language: "es".into(),
            ai_audio: None,
            ai_job: None,
            ai_result: None,
            ai_document: None,
        }
    }
}

pub fn render_tab_lyrics(ui: &mut Ui, state: &mut AppState) {
    let ui_id = egui::Id::new("native_lyrics_editor_state");
    let mut editor = ui
        .ctx()
        .data_mut(|data| data.get_temp::<LyricsUi>(ui_id))
        .unwrap_or_default();
    if editor.document != Some(state.document.id) {
        editor.document = Some(state.document.id);
        editor.drag = None;
        editor.pending_before = None;
        editor.show_bulk_editor = false;
        editor.confirm_clear = false;
        editor.ai_audio = preferred_transcription_audio(state).0;
    }
    poll_transcription(&mut editor);
    let mut lyrics = editor
        .drag
        .as_ref()
        .map(|d| d.preview.clone())
        .unwrap_or_else(|| state.document.lyrics.clone());
    let compact = is_compact(ui.ctx());
    let shown = compact.then(|| pane(ui, "lyrics", &["Líneas", "Sílabas"]));
    let size = ui.available_size().max(vec2(0.0, 0.0));
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    // On a phone each pane takes the whole width in turn.
    let gap = if compact { 0.0 } else { ui.spacing().item_spacing.x.min(rect.width()) };
    let sidebar_width = match shown {
        Some(0) => rect.width(),
        Some(_) => 0.0,
        None => 320.0_f32.min((rect.width() - gap) * 0.40),
    };
    let sidebar_rect = Rect::from_min_size(rect.min, vec2(sidebar_width, rect.height()));
    let editor_rect =
        Rect::from_min_max(Pos2::new(sidebar_rect.right() + gap, rect.top()), rect.max);
    ui.painter().line_segment(
        [
            Pos2::new(sidebar_rect.right() + gap * 0.5, rect.top()),
            Pos2::new(sidebar_rect.right() + gap * 0.5, rect.bottom()),
        ],
        Stroke::new(1.0_f32, COLOR_BORDER),
    );
    let mut sidebar = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("lyrics_sidebar_pane")
            .max_rect(sidebar_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    sidebar.set_clip_rect(ui.clip_rect().intersect(sidebar_rect));
    if shown != Some(1) {
        egui::ScrollArea::vertical()
            .id_salt("lyrics_lines_scroll")
            .max_height(sidebar_rect.height())
            .auto_shrink([false, false])
            .show(&mut sidebar, |ui| {
                render_sidebar(ui, state, &mut lyrics, &mut editor)
            });
    }
    let mut detail = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("lyrics_editor_pane")
            .max_rect(editor_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    detail.set_clip_rect(ui.clip_rect().intersect(editor_rect));
    if shown != Some(0) {
        if !compact {
            detail.heading("Sílabas");
        }
        if !crate::studio::WEB {
            render_native_lyrics_preview(&mut detail, state, &mut lyrics, &mut editor);
        }
        let detail_scroll_height = detail.available_height().max(0.0);
        egui::ScrollArea::vertical()
            .id_salt("lyrics_editor_scroll")
            .max_height(detail_scroll_height)
            .auto_shrink([false, false])
            .show(&mut detail, |ui| {
                render_detail(ui, state, &mut lyrics, &mut editor)
            });
    }

    if editor.show_bulk_editor {
        let mut open = true;
        egui::Window::new("📝 Edición Masiva de Letras (Texto Completo / LRC)")
            .id(egui::Id::new("bulk_lyrics_editor_modal"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(vec2(600.0, 480.0))
            .fit(ui.ctx()).show(ui.ctx(), |ui| {
                ui.label(egui::RichText::new("Edita el LRC completo, pega YRC/JSON/YAML o escribe texto plano (una línea por frase):").color(COLOR_TEXT_MUTED));
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut editor.mode, SyncMode::Words, "Por palabras");
                    ui.selectable_value(&mut editor.mode, SyncMode::Phrases, "Por frase");
                    ui.separator();
                    ui.checkbox(&mut editor.append, "Añadir a la pista actual");
                });
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut editor.raw)
                                .desired_width(ui.available_width())
                                .desired_rows(16)
                                .font(egui::TextStyle::Monospace),
                        );
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("💾 Aplicar y Sincronizar Todo").clicked() {
                        import_into_track(state, &mut lyrics, &editor, false);
                        editor.show_bulk_editor = false;
                    }
                    if ui.button("Cancelar").clicked() {
                        editor.show_bulk_editor = false;
                    }
                });
            });
        if !open {
            editor.show_bulk_editor = false;
        }
    }

    let pointer_down = ui.ctx().input(|i| i.pointer.primary_down());
    let dirty = lyrics != state.document.lyrics;
    if editor.drag.is_none() && (dirty || editor.pending_before.is_some()) {
        if pointer_down {
            if editor.pending_before.is_none() && dirty {
                editor.pending_before = Some(state.document.lyrics.clone());
            }
            state.document.lyrics = lyrics.clone();
        } else {
            let before = editor
                .pending_before
                .take()
                .unwrap_or_else(|| state.document.lyrics.clone());
            if lyrics != before {
                let selected_word = state
                    .selected_lyrics_line
                    .and_then(|line| editor.track.lines(&lyrics).get(line))
                    .and_then(|line| {
                        state
                            .selected_lyrics_word
                            .and_then(|word| line.words.get(word))
                    })
                    .cloned();
                for line in editor.track.lines_mut(&mut lyrics) {
                    line.words.sort_by(|a, b| a.time.total_cmp(&b.time));
                }
                let selected = state
                    .selected_lyrics_line
                    .and_then(|index| editor.track.lines(&lyrics).get(index))
                    .cloned();
                editor
                    .track
                    .lines_mut(&mut lyrics)
                    .sort_by(|a, b| a.time.total_cmp(&b.time));
                state.selected_lyrics_line = selected.and_then(|line| {
                    editor
                        .track
                        .lines(&lyrics)
                        .iter()
                        .position(|candidate| *candidate == line)
                });
                state.selected_lyrics_word = state.selected_lyrics_line.and_then(|line| {
                    selected_word.and_then(|word| {
                        editor.track.lines(&lyrics)[line]
                            .words
                            .iter()
                            .position(|candidate| *candidate == word)
                    })
                });
                state.document.lyrics = before.clone();
                state.history.execute(
                    Command::SetLyrics {
                        old_lyrics: Box::new(before),
                        new_lyrics: Box::new(lyrics.clone()),
                    },
                    &mut state.document,
                );
            }
        }
    }

    ui.ctx().data_mut(|data| data.insert_temp(ui_id, editor));
}

fn render_sans_dialogue(ui: &mut Ui, settings: &mut Option<editor_core::document::SansDialogue>) {
    let mut enabled = settings.as_ref().is_some_and(|dialogue| dialogue.enabled);
    if ui.checkbox(&mut enabled, "Activar diálogo de Sans").changed() {
        settings.get_or_insert_with(Default::default).enabled = enabled;
    }
    let Some(dialogue) = settings.as_mut().filter(|dialogue| dialogue.enabled) else { return; };
    ui.collapsing("Frases y voz de Sans", |ui| {
        ui.small("Una frase por línea. Sans elige una al azar.");
        for (label, phrases) in [
            ("Inicio del nivel", &mut dialogue.on_start),
            ("Buena racha", &mut dialogue.on_streak),
            ("Racha perdida", &mut dialogue.on_streak_lost),
            ("Fallos", &mut dialogue.on_miss),
            ("Frases espontáneas", &mut dialogue.on_idle),
            ("Fin del nivel", &mut dialogue.on_finish),
        ] {
            ui.collapsing(label, |ui| {
                let mut text = phrases.join("\n");
                if ui.add(egui::TextEdit::multiline(&mut text).desired_rows(4)).changed() {
                    *phrases = text.split('\n').map(str::to_owned).collect();
                }
            });
        }
        ui.collapsing("Animación de los diálogos", |ui| {
            ui.small("Se aplica a las reacciones y a las frases que no tengan una animación propia.");
            render_anim_editor_ui(ui, &mut dialogue.animation, "anim_sans", false, None);
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Elegir voz…").clicked() {
                file_dialog::open(VOICE_FILE, "Voz", &["wav", "ogg", "mp3"]);
            }
            if let Some(path) = file_dialog::take(VOICE_FILE) {
                dialogue.voice_file = path.to_string_lossy().into_owned();
            }
            if !dialogue.voice_file.is_empty() && ui.button("Quitar voz").clicked() {
                dialogue.voice_file.clear();
            }
        });
        if let Some(name) = std::path::Path::new(&dialogue.voice_file).file_name() {
            ui.small(name.to_string_lossy()).on_hover_text(&dialogue.voice_file);
        }
        ui.horizontal(|ui| {
            ui.label("Velocidad de la voz");
            ui.add(egui::DragValue::new(&mut dialogue.voice_speed_percent).range(75..=250).suffix(" %"));
        });
    });
}

fn render_sidebar(
    ui: &mut Ui,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
    editor: &mut LyricsUi,
) {
    ui.heading("Letras");
    ui.collapsing("Fuente de letras y HUD", |ui| {
        crate::font_settings::render_live_picker(ui, state);
    });
    ui.checkbox(&mut lyrics.disable_default_pop, "Quitar pop predeterminado")
        .on_hover_text("Quita el salto y el aumento de tamaño al cantar. Se guarda para este nivel.");
    if state.document.is_megalovania() {
        render_sans_dialogue(ui, &mut lyrics.sans_dialogue);
    }
    let old_track = editor.track;
    egui::ComboBox::from_id_salt("lyrics_track")
        .selected_text(editor.track.label())
        .show_ui(ui, |ui| {
            for track in [
                LyricsTrack::Main,
                LyricsTrack::Translation,
                LyricsTrack::Romanization,
            ] {
                ui.selectable_value(&mut editor.track, track, track.label());
            }
        });
    if old_track != editor.track {
        state.selected_lyrics_line = None;
        state.selected_lyrics_word = None;
        editor.drag = None;
    }
    if let Some(path) = file_dialog::take(LYRICS_FILE) {
        let yaml = path.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("yaml") || extension.eq_ignore_ascii_case("yml")
        });
        match editor_platform::fs::read_to_string(path) {
            Ok(content) => {
                editor.raw = content;
                import_into_track(state, lyrics, editor, yaml);
            }
            Err(error) => {
                state.set_status(format!("No se pudo leer la letra: {error}"), COLOR_ERROR)
            }
        }
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if ui.button("+ Añadir Línea").clicked() {
            let time = state.audio.playhead_seconds;
            let mut line = LyricsLine::new(time, "Nueva línea");
            line.words = distribute_words_across_line(&line.text, time, 2.5);
            let lines = editor.track.lines_mut(lyrics);
            lines.push(line);
            state.selected_lyrics_line = Some(lines.len() - 1);
            state.selected_lyrics_word = None;
        }
        if ui.button("📝 Editar / Pegar LRC…").clicked() {
            editor.raw = export_enhanced_lrc(editor.track.lines(lyrics));
            editor.append = false;
            editor.show_bulk_editor = true;
        }
        ui.menu_button("Más…", |ui| {
            if ui.button("Importar letra…").clicked() {
                ui.close_menu();
                file_dialog::open(LYRICS_FILE, "Letras", &["lrc", "yrc", "json", "yaml", "yml", "txt"]);
            }
            ui.menu_button("Exportar letra", |ui| {
                for (label, format) in [
                    ("LRC por línea", 0),
                    ("LRC por palabra", 1),
                    ("YRC por palabra", 2),
                    ("JSON con todas las pistas", 3),
                ] {
                    if ui.button(label).clicked() {
                        export_file(state, lyrics, editor.track, format);
                        ui.close_menu();
                    }
                }
            });
            ui.separator();
            if ui
                .add_enabled(
                    !editor.track.lines(lyrics).is_empty(),
                    egui::Button::new(egui::RichText::new("Vaciar pista…").color(COLOR_ERROR)),
                )
                .clicked()
            {
                editor.confirm_clear = true;
                ui.close_menu();
            }
        });
        if editor.confirm_clear {
            if ui
                .button(egui::RichText::new("Confirmar vaciar").color(COLOR_ERROR))
                .clicked()
            {
                editor.track.lines_mut(lyrics).clear();
                state.selected_lyrics_line = None;
                state.selected_lyrics_word = None;
                editor.confirm_clear = false;
                state.set_status("Pista de letras vaciada. Puedes deshacer.", COLOR_WARNING);
            }
            if ui.button("Cancelar").clicked() {
                editor.confirm_clear = false;
            }
        }
    });
    ui.collapsing("Desplazar pista", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, delta) in [
                ("-100 ms", -0.1),
                ("-50 ms", -0.05),
                ("+50 ms", 0.05),
                ("+100 ms", 0.1),
            ] {
                if ui.button(label).clicked() {
                    shift_track(editor.track.lines_mut(lyrics), delta);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut editor.offset)
                    .speed(0.01)
                    .suffix(" s"),
            );
            if ui.button("Desplazar").clicked() {
                shift_track(editor.track.lines_mut(lyrics), editor.offset);
            }
        });
    });
    ui.separator();
    for (index, line) in editor.track.lines(lyrics).iter().enumerate() {
        let selected = state.selected_lyrics_line == Some(index);
        let current = state.audio.playhead_seconds >= line.time
            && state.audio.playhead_seconds <= line_end(line);
        ui.horizontal(|ui| {
            let color = if current {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_MUTED
            };
            if ui
                .selectable_label(
                    selected,
                    egui::RichText::new(format!("{:.2}s", line.time)).color(color),
                )
                .clicked()
            {
                state.selected_lyrics_line = Some(index);
                state.selected_lyrics_word = None;
                state.audio.seek(line.time);
                editor.scroll = (line.time - 0.5).max(0.0);
            }
            if ui
                .selectable_label(
                    selected,
                    if line.text.is_empty() {
                        "(Línea vacía)"
                    } else {
                        &line.text
                    },
                )
                .clicked()
            {
                state.selected_lyrics_line = Some(index);
                state.selected_lyrics_word = None;
            }
        });
    }
}

fn shift_track(lines: &mut [LyricsLine], delta: f32) {
    if !delta.is_finite() {
        return;
    }
    let earliest = lines
        .iter()
        .flat_map(|line| std::iter::once(line.time).chain(line.words.iter().map(|word| word.time)))
        .fold(f32::INFINITY, f32::min);
    let delta = delta.max(-earliest);
    for line in lines {
        line.time += delta;
        for word in &mut line.words {
            word.time += delta;
        }
    }
}

fn import_into_track(state: &mut AppState, lyrics: &mut LyricsDocument, editor: &LyricsUi, yaml: bool) {
    let imported = if yaml {
        import_yaml_lyrics(&editor.raw, editor.mode)
    } else {
        import_or_plain_lyrics(&editor.raw, editor.mode, state.audio.playhead_seconds.max(0.0))
    };
    match imported {
        Ok(imported) => {
            let count = imported.main.len();
            if editor.track == LyricsTrack::Main && !editor.append {
                // Preserve auxiliary tracks when a plain LRC replaces main.
                lyrics.main = imported.main;
                if imported.translation.is_some() {
                    lyrics.translation = imported.translation;
                }
                if imported.romanization.is_some() {
                    lyrics.romanization = imported.romanization;
                }
            } else {
                let target = editor.track.lines_mut(lyrics);
                if !editor.append {
                    target.clear();
                }
                target.extend(imported.main);
                target.sort_by(|a, b| a.time.total_cmp(&b.time));
            }
            state.selected_lyrics_line = None;
            state.selected_lyrics_word = None;
            state.set_status(
                format!("{count} frases sincronizadas en {}.", editor.track.label()),
                COLOR_SUCCESS,
            );
        }
        Err(error) => state.set_status(error, COLOR_ERROR),
    }
}

fn export_file(state: &mut AppState, lyrics: &LyricsDocument, track: LyricsTrack, format: u8) {
    let (extension, content) = match format {
        0 => ("lrc", Ok(export_lrc(track.lines(lyrics)))),
        1 => ("lrc", Ok(export_enhanced_lrc(track.lines(lyrics)))),
        2 => ("yrc", Ok(export_yrc(track.lines(lyrics)))),
        _ => ("json", serde_json::to_string_pretty(lyrics)),
    };
    let Ok(content) = content else {
        state.set_status("No se pudo generar la letra.", COLOR_ERROR);
        return;
    };
    if let Some(path) = file_dialog::save("Letra", extension, &format!("lyrics.{extension}")) {
        let written = editor_platform::fs::write(&path, content)
            .map_err(|error| error.to_string())
            .and_then(|()| file_dialog::deliver(&path));
        match written {
            Ok(()) => state.set_status("Letra exportada.", COLOR_SUCCESS),
            Err(error) => {
                state.set_status(format!("No se pudo guardar la letra: {error}"), COLOR_ERROR)
            }
        }
    }
}

fn render_detail(
    ui: &mut Ui,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
    editor: &mut LyricsUi,
) {
    if editor.track != LyricsTrack::Main || !state.live_sync.is_running() {
        render_karaoke(ui, editor.track.lines(lyrics), state.audio.playhead_seconds);
    }
    if let Some((index, line)) = state.selected_lyrics_line.and_then(|index| {
        editor.track.lines(lyrics).get(index).map(|line| (index, line))
    }) {
        let mut copy_layout = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("▶ Repetir frase").clicked() {
                state.audio.seek(line.time);
                state.audio.play();
            }
            copy_layout = ui
                .add_enabled(
                    line.words.iter().any(|word| word.position.is_some() || word.scale.is_some()),
                    egui::Button::new("Copiar posición y tamaño a frases iguales"),
                )
                .on_hover_text("Copia la posición y la escala de cada palabra o sílaba, incluidos los valores predeterminados, a las frases iguales de la pista.")
                .on_disabled_hover_text("Cambia la posición o la escala de al menos una palabra de la frase para poder copiarla.")
                .clicked();
        });
        if copy_layout {
            let (updated, different_segments) =
                copy_repeated_phrase_layout(editor.track.lines_mut(lyrics), index);
            let mut message = match updated {
                0 => "No hay otras frases iguales para actualizar.".to_owned(),
                1 => "Posición y tamaño copiados a 1 frase.".to_owned(),
                count => format!("Posición y tamaño copiados a {count} frases."),
            };
            match different_segments {
                0 => {}
                1 => message.push_str(" Una frase igual tiene otros segmentos."),
                count => message.push_str(&format!(" {count} frases iguales tienen otros segmentos.")),
            }
            let color = if updated > 0 { COLOR_SUCCESS } else { COLOR_TEXT_MUTED };
            state.set_status(message, color);
        }
    }
    ui.horizontal_wrapped(|ui| {
        let has_line = state
            .selected_lyrics_line
            .is_some_and(|index| index < editor.track.lines(lyrics).len());
        if ui
            .add_enabled(has_line, egui::Button::new("Frase fin en cursor"))
            .clicked()
        {
            let index = state.selected_lyrics_line.unwrap();
            set_line_end(
                &mut editor.track.lines_mut(lyrics)[index],
                state.audio.playhead_seconds,
            );
        }
        if ui
            .add_enabled(has_line, egui::Button::new("+ Sílaba en cursor"))
            .clicked()
        {
            let index = state.selected_lyrics_line.unwrap();
            let line = &mut editor.track.lines_mut(lyrics)[index];
            if let Some(previous) = line.words.last_mut() {
                if !previous.text.ends_with(char::is_whitespace) {
                    previous.text.push(' ');
                }
            }
            line.words.push(LyricsWord::new(state.audio.playhead_seconds.max(line.time), 0.3, "palabra"));
            line.words.sort_by(|a, b| a.time.total_cmp(&b.time));
            rebuild_line_text(line);
            state.selected_lyrics_word = None;
        }
        ui.checkbox(&mut editor.follow, "Seguir reproducción");
        ui.separator();
        ui.label(egui::RichText::new("Zoom").color(COLOR_TEXT_MUTED));
        ui.add(
            egui::Slider::new(&mut editor.zoom, 15.0..=700.0)
                .logarithmic(true)
                .suffix(" px/s"),
        );
        ui.label(egui::RichText::new("Inicio").color(COLOR_TEXT_MUTED));
        ui.add(
            egui::DragValue::new(&mut editor.scroll)
                .speed(0.1)
                .range(0.0..=86400.0)
                .suffix(" s"),
        );
        if ui.button("Ir al cursor").clicked() {
            editor.scroll = (state.audio.playhead_seconds - 1.0).max(0.0);
        }
        ui.label(egui::RichText::new("?").color(COLOR_TEXT_MUTED)).on_hover_text(
            if crate::studio::WEB {
                "Arrastra una frase para moverla; arrastra el borde derecho para su duración. Toca dos veces una sílaba para editarla."
            } else {
                "Arrastra una frase para moverla; arrastra el borde derecho para su duración. Doble clic en una sílaba para editarla. Rueda: desplazar; Ctrl + rueda: zoom."
            },
        );
    });
    render_timeline(ui, state, lyrics, editor);
    ui.separator();
    render_line_inspector(ui, state, lyrics, editor);
    if !ui.ctx().wants_keyboard_input() && ui.input(|input| input.key_pressed(egui::Key::Delete)) {
        if let Some(index) = state.selected_lyrics_line {
            let lines = editor.track.lines_mut(lyrics);
            if let Some(line) = lines.get_mut(index) {
                if let Some(word) = state
                    .selected_lyrics_word
                    .filter(|word| *word < line.words.len())
                {
                    line.words.remove(word);
                    rebuild_line_text(line);
                    state.selected_lyrics_word = None;
                } else {
                    lines.remove(index);
                    state.selected_lyrics_line = None;
                }
            }
        }
    }
    ui.separator();
    render_transcription(ui, state, lyrics, editor);
}

fn render_native_lyrics_preview(
    ui: &mut Ui,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
    editor: &mut LyricsUi,
) {
    let available_height = ui.available_height().max(0.0);
    egui::CollapsingHeader::new("Animaciones en tiempo real · Unity")
        .default_open(true)
        .show(ui, |ui| {
            let has_positioned_words = state.document.lyrics.main.iter()
                .any(|line| line.words.iter().any(|word| word.position.is_some()));
            if !cfg!(test) && !editor.native_preview_attempted && !state.document.lyrics.main.is_empty() {
                editor.native_preview_attempted = true;
                if !state.live_sync.is_running() {
                    if let Err(error) = state.live_sync.start() { state.live_sync.last_error = Some(error); }
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Slider::new(&mut editor.native_preview_height_percent, 25..=65)
                        .suffix(" %")
                        .text("Altura de vista"),
                );
                ui.add_enabled(
                    !has_positioned_words,
                    egui::Checkbox::new(&mut editor.native_preview_focus, "Ampliar letras"),
                ).on_disabled_hover_text("La vista completa muestra las posiciones de las palabras en el nivel.");
                if editor.track == LyricsTrack::Main {
                    ui.small("Arrastra una palabra para moverla");
                }
            });
            if !state.live_sync.is_running() && state.live_sync.texture.is_none() {
                if let Some(error) = &state.live_sync.last_error {
                    ui.colored_label(COLOR_ERROR, error);
                }
                return;
            }

            // Reserving the same viewport during each Unity refresh keeps the inspector's
            // scroll range stable while the new revision is being rendered.
            let height = (available_height * f32::from(editor.native_preview_height_percent) / 100.0)
                .min((ui.available_height() - 120.0).max(0.0));
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            painter.rect_filled(rect, 6.0, Color32::BLACK);
            if let Some(texture) = &state.live_sync.texture {
                let uv = lyrics_preview_uv(state, editor.native_preview_focus && !has_positioned_words);
                let aspect = 16.0 / 9.0 * uv.width() / uv.height();
                let frame_size = vec2(size.x.min(size.y * aspect), size.y.min(size.x / aspect));
                let frame = Rect::from_center_size(rect.center(), frame_size);
                painter.image(texture.id(), frame, uv, Color32::WHITE);
                if editor.track == LyricsTrack::Main && editor.drag.is_none() && frame.is_positive() {
                    lyric_position_drag::interact(ui, frame, uv, state, lyrics);
                }
            }
            let status = state.live_sync.last_error.as_deref().map(|error| (error, COLOR_ERROR))
                .or_else(|| (!state.live_sync.frame_is_current())
                    .then_some(("Actualizando animaciones del nivel…", COLOR_TEXT_MUTED)));
            if let Some((message, color)) = status {
                let galley = painter.layout(
                    message.to_owned(),
                    egui::FontId::proportional(12.0),
                    color,
                    (rect.width() - 24.0).max(0.0),
                );
                let label = Rect::from_min_size(rect.min + vec2(8.0, 8.0), galley.size() + vec2(8.0, 6.0));
                painter.rect_filled(label, 4.0, COLOR_PANEL);
                painter.galley(label.min + vec2(4.0, 3.0), galley, color);
            }
        });
}

fn lyrics_preview_uv(state: &AppState, focus: bool) -> Rect {
    let full = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
    if !focus {
        return full;
    }
    let widget = state.document.ui_layout.as_ref()
        .and_then(|layout| layout.widgets.iter().find(|widget| widget.id == "lyrics"))
        .or_else(|| state.live_sync.status.ui_defaults.as_ref()
            .and_then(|layout| layout.widgets.iter().find(|widget| widget.id == "lyrics")));
    if let Some(widget) = widget {
        let center = egui::pos2(
            (widget.x + widget.width * 0.5) / 1920.0,
            (widget.y + widget.height * 0.5) / 1080.0,
        );
        let width = (widget.width * widget.scale / 1920.0).clamp(0.1, 1.0);
        let height = (widget.height * widget.scale / 1080.0).clamp(0.1, 1.0);
        let crop = Rect::from_center_size(center, vec2(width, height)).intersect(full);
        if crop.is_positive() {
            return crop;
        }
    }
    full
}

fn render_karaoke(ui: &mut Ui, lines: &[LyricsLine], time: f32) {
    let (response, painter) =
        ui.allocate_painter(vec2(ui.available_width(), 52.0), egui::Sense::hover());
    let rect = response.rect;
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    painter.rect_filled(rect, 6.0, COLOR_PANEL);
    if let Some(line) = lines
        .iter()
        .rev()
        .find(|line| time >= line.time && time <= line_end(line) + 0.4)
    {
        // Offset de frase
        let line_offset = line.anim.as_ref().and_then(|a| a.offset.as_ref()).map(|o| vec2(o.x, o.y)).unwrap_or(vec2(0.0, 0.0));
        let center_y = rect.center().y + line_offset.y;
        let mut x = rect.left() + 12.0 + line_offset.x;

        if line.words.is_empty() {
            painter.text(
                Pos2::new(x, center_y),
                Align2::LEFT_CENTER,
                &line.text,
                egui::FontId::proportional(18.0),
                COLOR_TEXT_PRIMARY,
            );
        }
        for (w_idx, word) in line.words.iter().enumerate() {
            let active = time >= word.time && time < word.time + word.duration;
            let word_offset = word.anim.as_ref().and_then(|a| a.offset.as_ref()).map(|o| vec2(o.x, o.y)).unwrap_or(vec2(0.0, 0.0));

            // Evaluar efectos dinámicos en vivo (wave, pulse, bounce de karaoke)
            let mut anim_scale = 1.0_f32;
            let mut anim_offset_y = 0.0_f32;
            let alpha = if active { 1.0_f32 } else if time >= word.time { 0.9_f32 } else { 0.35_f32 };

            if active {
                let p = ((time - word.time) / word.duration.max(0.01)).clamp(0.0, 1.0);
                anim_scale = 1.0 + 0.22 * (p * std::f32::consts::PI).sin();
                anim_offset_y = -4.0 * (p * std::f32::consts::PI).sin();
            }

            // Aplicar efectos configurados (si existen)
            let anim_ref = word.anim.as_ref().or(line.anim.as_ref());
            if let Some(anim) = anim_ref {
                for eff in &anim.effects {
                    let speed = if eff.speed > 0.01 { eff.speed } else { 2.0 };
                    let amp = if eff.amp > 0.0 { eff.amp } else { 6.0 };
                    match eff.anim_type.to_lowercase().as_str() {
                        "wave" => {
                            let phase = time * speed * std::f32::consts::PI * 2.0 + w_idx as f32 * 0.4;
                            anim_offset_y += phase.sin() * (amp * 0.5);
                        }
                        "pulse" => {
                            let phase = time * speed * std::f32::consts::PI * 2.0;
                            anim_scale *= 1.0 + phase.sin() * (amp * 0.015);
                        }
                        _ => {}
                    }
                }
            }

            let base_color = if active {
                COLOR_ACCENT_TEAL
            } else if time >= word.time {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_MUTED
            };
            let color = Color32::from_rgba_premultiplied(
                (base_color.r() as f32 * alpha) as u8,
                (base_color.g() as f32 * alpha) as u8,
                (base_color.b() as f32 * alpha) as u8,
                (base_color.a() as f32 * alpha) as u8,
            );

            let font_size = 18.0 * anim_scale;
            let galley = painter.layout_no_wrap(word.text.clone(), egui::FontId::proportional(font_size), color);
            painter.galley(
                Pos2::new(x + word_offset.x, center_y - galley.size().y * 0.5 + word_offset.y + anim_offset_y),
                galley.clone(),
                color,
            );
            x += galley.size().x
                + if word.text.ends_with(char::is_whitespace) {
                    0.0
                } else {
                    5.0
                };
        }
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "…",
            egui::FontId::proportional(18.0),
            COLOR_TEXT_MUTED,
        );
    }
}

fn snapped_time(state: &AppState, time: f32) -> f32 {
    let tick = state.timing.seconds_to_tick(time.max(0.0));
    state
        .timing
        .tick_to_seconds(state.snap.snap(tick, state.document.resolution))
        .max(0.0)
}

fn render_timeline(
    ui: &mut Ui,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
    editor: &mut LyricsUi,
) {
    let (canvas, painter) = ui.allocate_painter(
        vec2(ui.available_width(), 185.0),
        egui::Sense::click_and_drag(),
    );
    let rect = canvas.rect;
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    painter.rect_filled(rect, 4.0, COLOR_PANEL);
    let visible_seconds = rect.width() / editor.zoom;
    if editor.follow && state.audio.is_playing && editor.drag.is_none() {
        editor.scroll = (state.audio.playhead_seconds - visible_seconds * 0.25).max(0.0);
    }
    if canvas.hovered() {
        let delta = ui.input(|input| input.smooth_scroll_delta);
        if ui.input(|input| input.modifiers.ctrl || input.modifiers.command) {
            editor.zoom = (editor.zoom * (delta.y * 0.005).exp()).clamp(15.0, 700.0);
        } else {
            editor.scroll = (editor.scroll - (delta.x + delta.y) / editor.zoom).max(0.0);
        }
    }
    let x = |time: f32| rect.left() + (time - editor.scroll) * editor.zoom;
    let start_tick = state.timing.seconds_to_tick(editor.scroll).max(0);
    let end_tick = state
        .timing
        .seconds_to_tick(editor.scroll + visible_seconds);
    let step = state.snap.ticks_per_step(state.document.resolution).max(1);
    let seconds_per_step = (state.timing.tick_to_seconds(start_tick + step)
        - state.timing.tick_to_seconds(start_tick))
    .max(0.00001);
    let draw_step = step * (6.0 / (seconds_per_step * editor.zoom)).ceil().max(1.0) as i64;
    for (tick, position_in_meter) in
        super::tab_notes::grid_marks(state, start_tick, end_tick, draw_step)
    {
        let time = state.timing.tick_to_seconds(tick);
        let position = x(time);
        if position > rect.right() {
            break;
        }
        if position < rect.left() {
            continue;
        }
        let major = tick == position_in_meter.measure_start;
        painter.line_segment(
            [
                Pos2::new(position, rect.top()),
                Pos2::new(position, rect.bottom()),
            ],
            Stroke::new(
                1.0_f32,
                if major {
                    COLOR_BORDER
                } else {
                    Color32::from_gray(35)
                },
            ),
        );
        if major {
            painter.text(
                Pos2::new(position + 3.0, rect.top() + 4.0),
                Align2::LEFT_TOP,
                format!("M{} · {:.1}s", position_in_meter.measure, time),
                egui::FontId::monospace(10.0),
                COLOR_TEXT_MUTED,
            );
        }
    }
    let mut active_drag = None;
    let mut interaction = false;
    let lines = editor.track.lines(lyrics).to_vec();
    for (line_index, line) in lines.iter().enumerate() {
        let end = line_end(line);
        if x(end) < rect.left() || x(line.time) > rect.right() {
            continue;
        }
        let phrase = Rect::from_min_max(
            Pos2::new(x(line.time), rect.top() + 28.0),
            Pos2::new(x(end).max(x(line.time) + 14.0), rect.top() + 62.0),
        );
        let selected = state.selected_lyrics_line == Some(line_index);
        painter.rect_filled(
            phrase,
            3.0,
            if selected {
                Color32::from_rgb(87, 37, 75)
            } else {
                Color32::from_rgb(50, 29, 48)
            },
        );
        painter.rect_stroke(
            phrase,
            3.0,
            Stroke::new(
                1.0_f32,
                if selected {
                    COLOR_ACCENT_TEAL
                } else {
                    COLOR_BORDER
                },
            ),
        );
        painter.with_clip_rect(rect.intersect(phrase)).text(
            phrase.center(),
            Align2::CENTER_CENTER,
            &line.text,
            egui::FontId::proportional(12.0),
            COLOR_TEXT_PRIMARY,
        );
        let response = ui.interact(
            phrase.intersect(rect),
            ui.id().with(("vocal_phrase", line_index)),
            egui::Sense::click_and_drag(),
        );
        if response.clicked() || response.drag_started() {
            state.selected_lyrics_line = Some(line_index);
            state.selected_lyrics_word = None;
            interaction = true;
        }
        if response.drag_started() {
            let pointer_x = ui
                .input(|input| input.pointer.press_origin())
                .map(|p| p.x)
                .unwrap_or(phrase.left());
            editor.drag = Some(TimelineDrag {
                original: lyrics.clone(),
                preview: lyrics.clone(),
                line: line_index,
                word: None,
                resize: pointer_x >= phrase.right() - 9.0
                    || response.drag_started_by(egui::PointerButton::Secondary),
                delta_x: 0.0,
            });
        }
        if response.dragged() || response.drag_stopped() {
            active_drag = Some(response.drag_delta().x);
            interaction = true;
        }
        for (word_index, word) in line.words.iter().enumerate() {
            let block = Rect::from_min_size(
                Pos2::new(x(word.time), rect.top() + 88.0),
                vec2((word.duration * editor.zoom).max(12.0), 63.0),
            );
            if !block.intersects(rect) {
                continue;
            }
            let selected_word = selected && state.selected_lyrics_word == Some(word_index);
            painter.rect_filled(
                block,
                3.0,
                if selected_word {
                    Color32::from_rgb(40, 96, 88)
                } else {
                    Color32::from_rgb(37, 43, 60)
                },
            );
            painter.rect_stroke(
                block,
                3.0,
                Stroke::new(
                    1.0_f32,
                    if selected_word {
                        COLOR_ACCENT_TEAL
                    } else {
                        COLOR_BORDER
                    },
                ),
            );
            let text_painter = painter.with_clip_rect(rect.intersect(block));
            text_painter.text(
                Pos2::new(block.left() + 3.0, block.top() + 16.0),
                Align2::LEFT_CENTER,
                &word.text,
                egui::FontId::proportional(12.0),
                COLOR_TEXT_PRIMARY,
            );
            text_painter.text(
                Pos2::new(block.left() + 3.0, block.bottom() - 13.0),
                Align2::LEFT_CENTER,
                format!("{:.2}s", word.time),
                egui::FontId::monospace(9.0),
                COLOR_TEXT_MUTED,
            );
            let response = ui
                .interact(
                    block.intersect(rect),
                    ui.id().with(("vocal_word", line_index, word_index)),
                    egui::Sense::click_and_drag(),
                )
                .on_hover_text(format!(
                    "{}\nInicio: {:.3} s · Duración: {:.3} s",
                    word.text, word.time, word.duration
                ));
            if response.clicked() || response.drag_started() || response.double_clicked() {
                state.selected_lyrics_line = Some(line_index);
                state.selected_lyrics_word = Some(word_index);
                interaction = true;
            }
            if response.double_clicked() {
                ui.memory_mut(|memory| memory.request_focus(egui::Id::new("lyrics_word_text")));
            }
            if response.drag_started() {
                let pointer_x = ui
                    .input(|input| input.pointer.press_origin())
                    .map(|p| p.x)
                    .unwrap_or(block.left());
                editor.drag = Some(TimelineDrag {
                    original: lyrics.clone(),
                    preview: lyrics.clone(),
                    line: line_index,
                    word: Some(word_index),
                    resize: pointer_x >= block.right() - 8.0
                        || response.drag_started_by(egui::PointerButton::Secondary),
                    delta_x: 0.0,
                });
            }
            if response.dragged() || response.drag_stopped() {
                active_drag = Some(response.drag_delta().x);
                interaction = true;
            }
        }
    }
    if let Some(delta_x) = active_drag {
        if let Some(drag) = &mut editor.drag {
            drag.delta_x += delta_x;
            let mut preview = drag.original.clone();
            if let Some(line) = editor.track.lines_mut(&mut preview).get_mut(drag.line) {
                let delta = drag.delta_x / editor.zoom;
                if let Some(word_index) = drag.word {
                    if let Some(word) = line.words.get_mut(word_index) {
                        if drag.resize {
                            word.duration =
                                (snapped_time(state, word.time + word.duration + delta)
                                    - word.time)
                                    .max(0.01);
                        } else {
                            word.time = snapped_time(state, word.time + delta).max(line.time);
                        }
                    }
                } else if drag.resize {
                    set_line_end(line, snapped_time(state, line_end(line) + delta));
                } else {
                    move_line(line, snapped_time(state, line.time + delta));
                }
            }
            drag.preview = preview.clone();
            *lyrics = preview;
        }
    }
    if editor.drag.is_some() && !ui.input(|input| input.pointer.any_down()) {
        *lyrics = editor.drag.take().unwrap().preview;
    }
    if !interaction && (canvas.clicked() || canvas.dragged()) {
        if let Some(position) = canvas.interact_pointer_pos() {
            state
                .audio
                .seek((editor.scroll + (position.x - rect.left()) / editor.zoom).max(0.0));
        }
    }
    let playhead = x(state.audio.playhead_seconds);
    if playhead >= rect.left() && playhead <= rect.right() {
        painter.line_segment(
            [
                Pos2::new(playhead, rect.top()),
                Pos2::new(playhead, rect.bottom()),
            ],
            Stroke::new(2.0_f32, COLOR_ACCENT_TEAL),
        );
    }
}

enum AnimBulkAction {
    None,
    ApplyToAll(editor_core::document::LyricAnimSet),
    ResetAll,
}

fn render_anim_editor_ui(
    ui: &mut Ui,
    anim_opt: &mut Option<editor_core::document::LyricAnimSet>,
    id_salt: &str,
    is_word: bool,
    state: Option<&mut AppState>,
) -> AnimBulkAction {
    let mut bulk_action = AnimBulkAction::None;
    ui.group(|ui| {
        ui.horizontal(|ui| {
            let mut enabled = anim_opt.is_some();
            let label = if state.is_none() {
                "Activar animación del diálogo"
            } else if is_word {
                "Animación personalizada en Palabra"
            } else {
                "Animación y Offset de Frase"
            };
            if ui.checkbox(&mut enabled, label).changed() {
                if enabled {
                    *anim_opt = Some(editor_core::document::LyricAnimSet::default());
                } else {
                    *anim_opt = None;
                }
            }
        });

        let Some(anim) = anim_opt.as_mut() else { return; };

        // Offset de posición independiente
        ui.horizontal(|ui| {
            ui.label("Offset:");
            let mut offset = anim.offset.clone().unwrap_or_default();
            let mut changed = false;
            ui.label("X:");
            changed |= ui.add(egui::DragValue::new(&mut offset.x).speed(1.0).suffix(" px")).changed();
            ui.label("Y:");
            changed |= ui.add(egui::DragValue::new(&mut offset.y).speed(1.0).suffix(" px")).changed();
            if changed {
                anim.offset = Some(offset);
            }
            if ui.button("Restablecer").clicked() {
                anim.offset = None;
            }
        });

        if is_word && state.is_some() {
            let has_animation =
                !anim.r#in.is_empty() || !anim.out.is_empty() || !anim.effects.is_empty();
            if ui
                .add_enabled(
                    has_animation,
                    egui::Button::new("Aplicar animación a todas las palabras"),
                )
                .on_hover_text(
                    "Reemplaza las animaciones de todas las palabras de esta pista y conserva sus offsets.",
                )
                .clicked()
            {
                bulk_action = AnimBulkAction::ApplyToAll(anim.clone());
            }
        } else if let Some(state) = state {
            ui.horizontal(|ui| {
                if ui.button("⚡ Aplicar animación a TODAS las frases").clicked() {
                    bulk_action = AnimBulkAction::ApplyToAll(anim.clone());
                    state.set_status("Animación aplicada a todas las frases de la pista.", COLOR_SUCCESS);
                }
                if ui.button("Restablecer todas las frases").clicked() {
                    bulk_action = AnimBulkAction::ResetAll;
                    state.set_status("Animaciones eliminadas de todas las frases.", COLOR_WARNING);
                }
            });
        }

        // Ámbito: line / word / char
        ui.horizontal(|ui| {
            ui.label("Ámbito (Scope):");
            let mut current_scope = anim.scope.clone().unwrap_or_else(|| if is_word { "word".into() } else { "line".into() });
            let mut scope_changed = false;
            egui::ComboBox::from_id_salt(format!("{}_scope", id_salt))
                .selected_text(&current_scope)
                .show_ui(ui, |ui| {
                    if !is_word && ui.selectable_value(&mut current_scope, "line".into(), "Frase (line)").clicked() { scope_changed = true; }
                    if ui.selectable_value(&mut current_scope, "word".into(), "Palabra (word)").clicked() { scope_changed = true; }
                    if ui.selectable_value(&mut current_scope, "char".into(), "Carácter/Letra (char - espacio amplio)").clicked() { scope_changed = true; }
                });
            if scope_changed {
                anim.scope = Some(current_scope);
            }
        });

        // Presets rápidos
        ui.horizontal_wrapped(|ui| {
            ui.label("Presets:");
            if ui.button("Pop Karaoke").clicked() {
                anim.r#in = vec![editor_core::document::LyricAnimSpec {
                    anim_type: "scalePop".into(),
                    duration: 0.25,
                    ease: "outBack".into(),
                    ..Default::default()
                }];
                anim.out = vec![editor_core::document::LyricAnimSpec {
                    anim_type: "fade".into(),
                    duration: 0.2,
                    ..Default::default()
                }];
            }
            if ui.button("Dispersión Letras (Scatter)").clicked() {
                anim.scope = Some("char".into());
                anim.r#in = vec![editor_core::document::LyricAnimSpec {
                    anim_type: "scatterIn".into(),
                    duration: 0.5,
                    spread: 0.8,
                    stagger: 0.04,
                    ..Default::default()
                }];
                anim.out = vec![editor_core::document::LyricAnimSpec {
                    anim_type: "scatterOut".into(),
                    duration: 0.35,
                    spread: 0.8,
                    ..Default::default()
                }];
            }
            if ui.button("Lluvia (Rain)").clicked() {
                anim.scope = Some("char".into());
                anim.r#in = vec![editor_core::document::LyricAnimSpec {
                    anim_type: "rainIn".into(),
                    duration: 0.45,
                    spread: 0.8,
                    stagger: 0.03,
                    ..Default::default()
                }];
            }
        });

        // Lista de Entradas (máx 3)
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Animaciones de Entrada (In):").strong());
            if anim.r#in.len() < 3 && ui.button("+ Entrada").clicked() {
                anim.r#in.push(editor_core::document::LyricAnimSpec {
                    anim_type: "slideUp".into(),
                    duration: 0.35,
                    ..Default::default()
                });
            }
        });
        let mut remove_in = None;
        for (i, spec) in anim.r#in.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}.", i + 1));
                egui::ComboBox::from_id_salt(format!("{}_in_{}", id_salt, i))
                    .selected_text(&spec.anim_type)
                    .show_ui(ui, |ui| {
                        for t in ["slideUp", "slideDown", "slideLeft", "slideRight", "scalePop", "typewriter", "rotateIn", "scatterIn", "sweepIn", "rainIn", "riseIn", "spiralIn", "fade"] {
                            ui.selectable_value(&mut spec.anim_type, t.into(), t);
                        }
                    });
                ui.label("Dur:");
                ui.add(egui::DragValue::new(&mut spec.duration).speed(0.01).range(0.05..=5.0).suffix("s"));
                if spec.anim_type.to_lowercase().contains("scatter") || spec.anim_type.to_lowercase().contains("sweep") || spec.anim_type.to_lowercase().contains("rain") || spec.anim_type.to_lowercase().contains("spiral") {
                    ui.label("Spread:");
                    ui.add(egui::DragValue::new(&mut spec.spread).speed(0.05).range(0.1..=2.0));
                }
                if ui.button("x").clicked() {
                    remove_in = Some(i);
                }
            });
            render_anim_options(ui, spec, &format!("{id_salt}_in_options_{i}"), true);
        }
        if let Some(i) = remove_in {
            anim.r#in.remove(i);
        }

        // Lista de Salidas (máx 3)
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Animaciones de Salida (Out):").strong());
            if anim.out.len() < 3 && ui.button("+ Salida").clicked() {
                anim.out.push(editor_core::document::LyricAnimSpec {
                    anim_type: "fade".into(),
                    duration: 0.25,
                    ..Default::default()
                });
            }
        });
        let mut remove_out = None;
        for (i, spec) in anim.out.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}.", i + 1));
                egui::ComboBox::from_id_salt(format!("{}_out_{}", id_salt, i))
                    .selected_text(&spec.anim_type)
                    .show_ui(ui, |ui| {
                        for t in ["fade", "slideUp", "slideDown", "scaleDown", "scatterOut", "explodeOut"] {
                            ui.selectable_value(&mut spec.anim_type, t.into(), t);
                        }
                    });
                ui.label("Dur:");
                ui.add(egui::DragValue::new(&mut spec.duration).speed(0.01).range(0.05..=5.0).suffix("s"));
                if ui.button("x").clicked() {
                    remove_out = Some(i);
                }
            });
            render_anim_options(ui, spec, &format!("{id_salt}_out_options_{i}"), false);
        }
        if let Some(i) = remove_out {
            anim.out.remove(i);
        }

        // Efectos (máx 3)
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Efectos (Effects):").strong());
            if anim.effects.len() < 3 && ui.button("+ Efecto").clicked() {
                anim.effects.push(editor_core::document::LyricAnimSpec {
                    anim_type: "wave".into(),
                    amp: 6.0,
                    speed: 2.0,
                    ..Default::default()
                });
            }
        });
        let mut remove_eff = None;
        for (i, spec) in anim.effects.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}.", i + 1));
                egui::ComboBox::from_id_salt(format!("{}_eff_{}", id_salt, i))
                    .selected_text(&spec.anim_type)
                    .show_ui(ui, |ui| {
                        for t in ["wave", "shake", "pulse", "float"] {
                            ui.selectable_value(&mut spec.anim_type, t.into(), t);
                        }
                    });
                ui.label("Amp:");
                ui.add(egui::DragValue::new(&mut spec.amp).speed(0.5).range(1.0..=50.0));
                ui.label("Vel:");
                ui.add(egui::DragValue::new(&mut spec.speed).speed(0.1).range(0.1..=10.0));
                if ui.button("x").clicked() {
                    remove_eff = Some(i);
                }
            });
        }
        if let Some(i) = remove_eff {
            anim.effects.remove(i);
        }
    });
    bulk_action
}

fn render_anim_options(ui: &mut Ui, spec: &mut editor_core::document::LyricAnimSpec, id: &str, entrance: bool) {
    ui.push_id(id, |ui| {
        ui.collapsing("Tiempo, curva y distribución", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Retraso");
                ui.add(egui::DragValue::new(&mut spec.delay).speed(0.01).range(0.0..=5.0).suffix(" s"));
                ui.label("Desfase entre letras");
                ui.add(egui::DragValue::new(&mut spec.stagger).speed(0.005).range(0.0..=0.5).suffix(" s"));
                egui::ComboBox::from_id_salt("ease").selected_text(&spec.ease).show_ui(ui, |ui| {
                    for ease in ["linear", "inSine", "outSine", "inOutSine", "inQuad", "outQuad", "inBack", "outBack"] {
                        ui.selectable_value(&mut spec.ease, ease.into(), ease);
                    }
                });
            });
            if !entrance {
                ui.horizontal(|ui| { ui.label("Dispersión"); ui.add(egui::DragValue::new(&mut spec.spread).speed(0.05).range(0.1..=2.0)); });
            }
            ui.horizontal(|ui| { ui.label("Semilla de dispersión"); ui.add(egui::DragValue::new(&mut spec.seed)); });
        });
    });
}

fn render_line_inspector(
    ui: &mut Ui,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
    editor: &mut LyricsUi,
) {
    let Some(index) = state.selected_lyrics_line else {
        ui.label(
            egui::RichText::new("Selecciona una frase o sílaba para editarla.")
                .color(COLOR_TEXT_MUTED),
        );
        return;
    };
    let lines = editor.track.lines_mut(lyrics);
    if index >= lines.len() {
        state.selected_lyrics_line = None;
        return;
    }
    let mut remove = false;
    let mut split = false;
    let mut merge = false;
    let has_next_line = index + 1 < lines.len();
    let line = &mut lines[index];
    ui.horizontal_wrapped(|ui| {
        ui.label("Inicio frase:");
        let mut time = line.time;
        if ui
            .add(
                egui::DragValue::new(&mut time)
                    .speed(0.01)
                    .range(0.0..=86400.0)
                    .suffix(" s"),
            )
            .changed()
        {
            move_line(line, time);
        }
        ui.label("Fin:");
        let mut end = line_end(line);
        if ui
            .add(
                egui::DragValue::new(&mut end)
                    .speed(0.01)
                    .range(line.time + 0.01..=86400.0)
                    .suffix(" s"),
            )
            .changed()
        {
            set_line_end(line, end);
        }
        if ui.button("Inicio en cursor").clicked() {
            move_line(line, state.audio.playhead_seconds);
        }
    });
    let phrase_text = ui.add(
        egui::TextEdit::singleline(&mut line.text)
            .id(egui::Id::new("lyrics_phrase_text"))
            .desired_width(ui.available_width())
            .hint_text("Texto completo de la frase"),
    );
    if let [segment] = line.words.as_mut_slice() {
        if phrase_text.changed()
            || (segment.text.trim() != line.text.trim()
                && ui
                    .button("Actualizar texto del segmento")
                    .on_hover_text("Usa el texto de la frase y conserva el tiempo y la animación del segmento.")
                    .clicked())
        {
            segment.text.clone_from(&line.text);
        }
    } else if !line.words.is_empty()
        && line.words.iter().map(|word| word.text.as_str()).collect::<String>().trim()
            != line.text.trim()
    {
        ui.small("Usá Distribuir Palabras Auto para aplicar el texto y recalcular los tiempos de los segmentos.");
    }
    let line_animation = render_anim_editor_ui(ui, &mut line.anim, "anim_line", false, Some(state));

    ui.horizontal_wrapped(|ui| {
        if ui.button("Distribuir Palabras Auto").clicked() {
            line.words = distribute_words_across_line(
                &line.text,
                line.time,
                (line_end(line) - line.time).max(0.05),
            );
            state.selected_lyrics_word = None;
        }
        split = ui
            .add_enabled(
                state
                    .selected_lyrics_word
                    .is_some_and(|w| w > 0 && w < line.words.len()),
                egui::Button::new("Dividir frase aquí"),
            )
            .clicked();
        merge = ui
            .add_enabled(has_next_line, egui::Button::new("Unir frase siguiente"))
            .clicked();
        remove = ui.button("Eliminar Línea").clicked();
    });
    if remove {
        lines.remove(index);
        state.selected_lyrics_line = None;
        state.selected_lyrics_word = None;
        return;
    }
    if split {
        split_line(lines, index, state.selected_lyrics_word.unwrap());
        state.selected_lyrics_word = None;
        return;
    }
    if merge {
        merge_next_line(lines, index);
        state.selected_lyrics_word = None;
    }
    match line_animation {
        AnimBulkAction::ApplyToAll(anim) => {
            for line in lines.iter_mut() {
                line.anim = Some(anim.clone());
            }
        }
        AnimBulkAction::ResetAll => {
            for line in lines.iter_mut() {
                line.anim = None;
            }
        }
        AnimBulkAction::None => {}
    }
    let line = &mut lines[index];
    let Some(word_index) = state.selected_lyrics_word.filter(|w| *w < line.words.len()) else {
        return;
    };
    ui.label(egui::RichText::new("Detalle de la Palabra Seleccionada:").strong());
    let mut word_changed = false;
    let next_exists = word_index + 1 < line.words.len();
    let word = &mut line.words[word_index];
    ui.horizontal_wrapped(|ui| {
        ui.label("Texto:");
        word_changed |= ui
            .add(
                egui::TextEdit::singleline(&mut word.text)
                    .id(egui::Id::new("lyrics_word_text"))
                    .desired_width(180.0),
            )
            .changed();
        ui.label("Tiempo:");
        ui.add(
            egui::DragValue::new(&mut word.time)
                .speed(0.01)
                .range(line.time..=86400.0)
                .suffix(" s"),
        );
        ui.label("Duración:");
        ui.add(
            egui::DragValue::new(&mut word.duration)
                .speed(0.01)
                .range(0.01..=600.0)
                .suffix(" s"),
        );
    });

    let mut position_to_copy = None;
    ui.push_id((editor.track.label(), index, word_index, "position"), |ui| {
        let mut positioned = word.position.is_some();
        if ui.checkbox(&mut positioned, "Posición propia en el nivel").changed() {
            word.position = positioned.then_some(LyricPosition { x: 960.0, y: 540.0 });
        }
        if let Some(position) = &mut word.position {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut position.x).prefix("X ").range(0.0..=1920.0));
                ui.add(egui::DragValue::new(&mut position.y).prefix("Y ").range(0.0..=1080.0));
                if ui
                    .button("Copiar posición a palabras iguales")
                    .on_hover_text("Aplica X e Y en esta pista. Ignora mayúsculas, espacios y signos de frase al principio y al final.")
                    .clicked()
                {
                    position_to_copy = Some((word_spelling(&word.text), *position));
                }
                ui.small("Centro de la palabra · 1920 × 1080 desde arriba a la izquierda");
            });
        }
        ui.horizontal(|ui| {
            ui.label("Escala de palabra");
            let mut percent = (word.scale.unwrap_or(1.0) * 100.0).round() as i32;
            if ui.add(egui::DragValue::new(&mut percent).range(10..=500).suffix(" %")).changed() {
                word.scale = (percent != 100).then_some(percent as f32 / 100.0);
            }
        });
    });

    let word_animation = render_anim_editor_ui(ui, &mut word.anim, "anim_word", true, Some(state));
    let characters = word.text.chars().count();
    ui.horizontal_wrapped(|ui| {
        ui.label("Dividir tras carácter:");
        editor.split_character = editor.split_character.clamp(1, characters.max(2) - 1);
        ui.add(egui::DragValue::new(&mut editor.split_character).range(1..=characters.max(2) - 1));
        if ui
            .add_enabled(characters > 1, egui::Button::new("Dividir sílaba"))
            .clicked()
        {
            split_word(line, word_index, editor.split_character);
        }
        if ui
            .add_enabled(next_exists, egui::Button::new("Unir sílaba siguiente"))
            .clicked()
        {
            merge_next_word(line, word_index);
        }
        if ui.button("Eliminar sílaba").clicked() {
            line.words.remove(word_index);
            state.selected_lyrics_word = None;
            word_changed = true;
        }
    });
    if word_changed {
        rebuild_line_text(line);
    }
    if let Some((spelling, position)) = position_to_copy {
        let mut changed = 0;
        if !spelling.is_empty() {
            for word in lines.iter_mut().flat_map(|line| &mut line.words) {
                if word.position != Some(position) && word_spelling(&word.text) == spelling {
                    word.position = Some(position);
                    changed += 1;
                }
            }
        }
        match changed {
            0 => state.set_status("No hay otras palabras iguales para actualizar.", COLOR_TEXT_MUTED),
            1 => state.set_status("Posición copiada a 1 palabra.", COLOR_SUCCESS),
            _ => state.set_status(format!("Posición copiada a {changed} palabras."), COLOR_SUCCESS),
        }
    }
    if let AnimBulkAction::ApplyToAll(animation) = word_animation {
        for word in lines.iter_mut().flat_map(|line| &mut line.words) {
            let mut copied = animation.clone();
            copied.offset = word.anim.as_mut().and_then(|anim| anim.offset.take());
            word.anim = Some(copied);
        }
        state.set_status("Animación aplicada a todas las palabras de la pista.", COLOR_SUCCESS);
    }
}

fn word_spelling(text: &str) -> String {
    text.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, ',' | '.' | ':' | ';' | '!' | '?' | '¡' | '¿' | '…')
    })
    .to_lowercase()
}

fn phrase_spelling(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split_whitespace()
        .map(word_spelling)
        .filter(|word| !word.is_empty())
}

fn copy_repeated_phrase_layout(lines: &mut [LyricsLine], source_index: usize) -> (usize, usize) {
    let source = &lines[source_index];
    let phrase: Vec<_> = phrase_spelling(&source.text).collect();
    if phrase.is_empty() {
        return (0, 0);
    }
    let layout: Vec<_> = source.words.iter()
        .map(|word| (word_spelling(&word.text), word.position, word.scale))
        .collect();

    let mut updated = 0;
    let mut different_segments = 0;
    for (index, line) in lines.iter_mut().enumerate() {
        if index == source_index || !phrase_spelling(&line.text).eq(phrase.iter().cloned()) {
            continue;
        }
        if line.words.len() != layout.len()
            || !line.words.iter().zip(&layout).all(|(word, (spelling, _, _))| {
                word_spelling(&word.text) == *spelling
            })
        {
            different_segments += 1;
            continue;
        }
        let mut changed = false;
        for (word, (_, position, scale)) in line.words.iter_mut().zip(&layout) {
            changed |= word.position != *position || word.scale != *scale;
            word.position = *position;
            word.scale = *scale;
        }
        updated += usize::from(changed);
    }
    (updated, different_segments)
}

fn poll_transcription(editor: &mut LyricsUi) {
    let result = editor
        .ai_job
        .as_ref()
        .and_then(TranscriptionJob::poll);
    if let Some(result) = result {
        editor.ai_result = Some(result);
        editor.ai_job = None;
    }
}

fn preferred_transcription_audio(state: &AppState) -> (Option<PathBuf>, bool) {
    if let Some(path) = state
        .audio
        .stems
        .iter()
        .find(|stem| stem.id == "vocals")
        .and_then(|stem| stem.path.clone())
    {
        (Some(path), true)
    } else {
        (state.loaded_audio_path.clone(), false)
    }
}

fn render_transcription(
    ui: &mut Ui,
    state: &mut AppState,
    lyrics: &mut LyricsDocument,
    editor: &mut LyricsUi,
) {
    ui.collapsing("Transcribir audio con IA (Deepgram)", |ui| {
        ui.label("Envía el archivo elegido a tu cuenta de Deepgram y recupera palabras con sus tiempos. Requiere una clave API propia y puede consumir saldo del proveedor.");
        ui.horizontal_wrapped(|ui| {
            ui.label("Clave API:");
            ui.add(egui::TextEdit::singleline(&mut editor.ai_key).password(true).desired_width(240.0));
            ui.label("Modelo:");
            ui.add(egui::TextEdit::singleline(&mut editor.ai_model).desired_width(90.0));
            ui.label("Idioma:");
            ui.add(egui::TextEdit::singleline(&mut editor.ai_language).desired_width(60.0).hint_text("es / auto"));
        });
        ui.small("La clave sólo se conserva durante esta sesión. También puedes usar MUSICGAME_DEEPGRAM_API_KEY. Idioma vacío o auto: detectar idioma.");
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(editor.ai_job.is_none(), egui::Button::new("Elegir audio o voz")).clicked() {
                file_dialog::open(AI_AUDIO, "Audio", file_dialog::AUDIO);
            }
            if let Some(path) = file_dialog::take(AI_AUDIO) {
                editor.ai_audio = Some(path);
            }
            let (preferred, is_vocals) = preferred_transcription_audio(state);
            let label = if is_vocals { "Usar voces de la canción" } else { "Usar audio de la canción" };
            if ui.add_enabled(editor.ai_job.is_none() && preferred.is_some(), egui::Button::new(label)).clicked() {
                editor.ai_audio = preferred;
                if !is_vocals {
                    state.set_status("No hay una pista de voces separada; se usará la mezcla de la canción.", COLOR_WARNING);
                }
            }
        });
        if !preferred_transcription_audio(state).1 && editor.ai_audio == state.loaded_audio_path && editor.ai_audio.is_some() {
            ui.small("No hay un stem de voces: se seleccionó la mezcla completa. Puedes elegir un archivo de voz separado.");
        }
        if let Some(path) = &editor.ai_audio { ui.label(path.display().to_string()); }
        if ui.add_enabled(editor.ai_job.is_none() && editor.ai_audio.is_some() && !editor.ai_key.trim().is_empty(),
            egui::Button::new("Enviar audio y transcribir")).clicked() {
            let path = editor.ai_audio.clone().unwrap();
            let options = TranscriptionOptions { api_key: editor.ai_key.clone(), model: editor.ai_model.clone(), language: editor.ai_language.clone() };
            editor.ai_result = None;
            match TranscriptionJob::start(ui.ctx(), path, options) {
                Ok(job) => editor.ai_job = Some(job),
                Err(error) => editor.ai_result = Some(Err(error)),
            }
            editor.ai_document = Some(state.document.id);
        }
        if editor.ai_job.is_some() {
            ui.horizontal(|ui| { ui.spinner(); ui.label("Transcribiendo… puedes seguir editando."); });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(result) = editor.ai_result.clone() {
            match result {
                Ok(lines) => {
                    let word_count: usize = lines.iter().map(|line| line.words.len()).sum();
                    ui.label(format!("Resultado: {} frases y {word_count} palabras. {}", lines.len(), lines.first().map(|l| l.text.as_str()).unwrap_or_default()));
                    let same_document = editor.ai_document == Some(state.document.id);
                    if !same_document { ui.colored_label(COLOR_WARNING, "El resultado pertenece a otra canción. Vuelve a abrirla para aplicarlo."); }
                    ui.horizontal_wrapped(|ui| {
                        for (label, append) in [("Reemplazar pista con resultado", false), ("Añadir resultado a pista", true)] {
                            if ui.add_enabled(same_document, egui::Button::new(label)).clicked() {
                                let target = editor.track.lines_mut(lyrics);
                                if !append { target.clear(); }
                                target.extend(lines.clone());
                                target.sort_by(|a, b| a.time.total_cmp(&b.time));
                                state.selected_lyrics_line = None;
                                state.selected_lyrics_word = None;
                                editor.ai_result = None;
                                state.set_status("Transcripción aplicada; puedes ajustar cada palabra y deshacer.", COLOR_SUCCESS);
                            }
                        }
                    });
                }
                Err(error) => { ui.colored_label(COLOR_ERROR, error); }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, Shape};

    struct Harness {
        context: Context,
        state: AppState,
        time: f64,
    }

    impl Harness {
        fn new() -> Self {
            let context = Context::default();
            apply_capcut_theme(&context);
            context.style_mut(|style| style.animation_time = 0.0);
            Self {
                context,
                state: AppState::new(),
                time: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Vec<Shape> {
            self.time += 0.02;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1380.0, 880.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            self.context
                .run(input, |context| {
                    egui::CentralPanel::default()
                        .show(context, |ui| render_tab_lyrics(ui, &mut self.state));
                })
                .shapes
                .into_iter()
                .map(|clipped| clipped.shape)
                .collect()
        }

        fn button(&mut self, text: &str) -> Pos2 {
            self.frame(vec![]);
            let shapes = self.frame(vec![]);
            fn find(shapes: &[Shape], text: &str) -> Option<Pos2> {
                for shape in shapes {
                    match shape {
                        Shape::Text(value) if value.galley.text() == text => {
                            return Some(value.pos + value.galley.size() * 0.5);
                        }
                        Shape::Vec(children) => {
                            if let Some(position) = find(children, text) {
                                return Some(position);
                            }
                        }
                        _ => {}
                    }
                }
                None
            }
            find(&shapes, text).unwrap_or_else(|| panic!("Missing button {text}"))
        }

        fn click(&mut self, position: Pos2) {
            self.frame(vec![
                Event::PointerMoved(position),
                Event::PointerButton {
                    pos: position,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::default(),
                },
            ]);
            self.frame(vec![Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::default(),
            }]);
        }
    }

    #[test]
    fn position_toggle_changes_only_the_selected_word_and_can_be_undone() {
        let mut harness = Harness::new();
        let mut line = LyricsLine::new(0.0, "Una frase");
        line.words = vec![LyricsWord::new(0.0, 0.5, "Una "), LyricsWord::new(0.5, 0.5, "frase")];
        harness.state.document.lyrics.main = vec![line];
        harness.state.selected_lyrics_line = Some(0);
        harness.state.selected_lyrics_word = Some(1);
        let initial = harness.state.document.lyrics.clone();
        let button = harness.button("Posición propia en el nivel");
        harness.click(button);
        let mut positioned = initial.clone();
        positioned.main[0].words[1].position = Some(LyricPosition { x: 960.0, y: 540.0 });
        assert_eq!(harness.state.document.lyrics, positioned);
        assert!(harness.state.undo());
        assert_eq!(harness.state.document.lyrics, initial);
    }

    #[test]
    fn copying_position_updates_matching_words_on_the_active_track_in_one_step() {
        let mut app = Harness::new();
        let position = LyricPosition { x: 1234.0, y: 625.0 };
        let mut first = LyricsLine::new(0.0, "Sí, si sí");
        first.words = vec![
            LyricsWord::new(0.0, 0.5, "Sí, "),
            LyricsWord::new(0.5, 0.5, "si "),
            LyricsWord::new(1.0, 0.5, "sí"),
        ];
        first.words[0].position = Some(position);
        first.words[2].position = Some(LyricPosition { x: 240.0, y: 310.0 });
        first.words[2].scale = Some(1.5);
        let mut second = LyricsLine::new(2.0, "¿SÍ?");
        second.words.push(LyricsWord::new(2.0, 0.75, "¿SÍ?"));
        app.state.document.lyrics.main = vec![first, second.clone()];
        app.state.document.lyrics.translation = Some(vec![second]);
        app.state.selected_lyrics_line = Some(0);
        app.state.selected_lyrics_word = Some(0);
        let original = app.state.document.lyrics.clone();

        let button_text = "Copiar posición a palabras iguales";
        let button = app.button(button_text);
        app.click(button);
        let mut expected = original.clone();
        expected.main[0].words[2].position = Some(position);
        expected.main[1].words[0].position = Some(position);
        assert_eq!(app.state.document.lyrics, expected);
        assert_eq!(app.state.selected_lyrics_word, Some(0));

        let button = app.button(button_text);
        app.click(button);
        assert!(app.state.undo());
        assert_eq!(app.state.document.lyrics, original);
        assert!(!app.state.history.can_undo());
    }

    #[test]
    fn copying_phrase_layout_keeps_repeated_words_in_order_and_preserves_timing() {
        let mut app = Harness::new();
        let left = Some(LyricPosition { x: 320.0, y: 235.0 });
        let right = Some(LyricPosition { x: 1180.0, y: 780.0 });
        let mut source = LyricsLine::new(0.0, "No, no vuelvas");
        source.words = vec![
            LyricsWord::new(0.0, 0.3, "No, "),
            LyricsWord::new(0.3, 0.5, "no "),
            LyricsWord::new(0.8, 0.7, "vuelvas"),
        ];
        source.words[0].position = left;
        source.words[0].scale = Some(2.0);
        source.words[1].position = right;

        let mut repeated = LyricsLine::new(2.0, "¿NO  NO VUELVAS?");
        repeated.words = vec![
            LyricsWord::new(2.0, 0.7, "¿NO "),
            LyricsWord::new(2.7, 0.2, "NO "),
            LyricsWord::new(2.9, 0.4, "VUELVAS?"),
        ];
        repeated.words[2].position = right;
        repeated.words[2].scale = Some(1.5);
        let mut segmented = source.clone();
        move_line(&mut segmented, 4.0);
        assert!(split_word(&mut segmented, 2, 4));
        let mut different = source.clone();
        move_line(&mut different, 6.0);
        different.words[0].position = None;
        different.words[2].text = "vengas".into();
        rebuild_line_text(&mut different);

        app.state.document.lyrics.main = vec![source, repeated.clone(), segmented, different];
        app.state.document.lyrics.translation = Some(vec![repeated]);
        app.state.selected_lyrics_line = Some(0);
        let original = app.state.document.lyrics.clone();

        let button = app.button("Copiar posición y tamaño a frases iguales");
        app.click(button);
        let mut expected = original.clone();
        expected.main[1].words[0].position = left;
        expected.main[1].words[0].scale = Some(2.0);
        expected.main[1].words[1].position = right;
        expected.main[1].words[2].position = None;
        expected.main[1].words[2].scale = None;
        assert_eq!(app.state.document.lyrics, expected);
        assert!(app.state.undo());
        assert_eq!(app.state.document.lyrics, original);
        assert!(!app.state.history.can_undo());
    }

    #[test]
    fn refreshing_unity_does_not_lose_the_inspector_scroll_position() {
        let mut harness = Harness::new();
        let mut line = LyricsLine::new(0.0, "Una frase");
        line.words = vec![LyricsWord::new(0.0, 0.5, "Una "), LyricsWord::new(0.5, 0.5, "frase")];
        harness.state.document.lyrics.main = vec![line];
        harness.state.selected_lyrics_line = Some(0);
        harness.state.selected_lyrics_word = Some(1);
        let sync = &mut harness.state.live_sync;
        sync.texture = Some(harness.context.load_texture(
            "lyrics-test-frame",
            egui::ColorImage::new([8, 8], Color32::BLACK),
            egui::TextureOptions::NEAREST,
        ));
        sync.is_connected_unity = true;
        (sync.status.width, sync.status.height) = sync.render_size;
        assert!(sync.frame_is_current());
        harness.frame(vec![]);
        harness.frame(vec![]);
        harness.frame(vec![
            Event::PointerMoved(egui::pos2(1300.0, 815.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -400.0),
                modifiers: Modifiers::default(),
            },
        ]);
        for _ in 0..8 {
            harness.frame(vec![]);
        }
        let scrolled = harness.button("Escala de palabra");
        assert!(scrolled.y < 850.0);
        harness.state.document.lyrics.main[0].words[1].scale = Some(1.5);
        harness.state.live_sync.beat_revision += 1;
        assert!(!harness.state.live_sync.frame_is_current());
        let pending = harness.button("Escala de palabra");
        harness.state.live_sync.status.beat_revision = harness.state.live_sync.beat_revision;
        let current = harness.button("Escala de palabra");
        assert!((pending.y - scrolled.y).abs() < 1.0);
        assert!((current.y - scrolled.y).abs() < 1.0);
    }

    #[test]
    fn dragging_a_rendered_word_previews_the_move_and_commits_one_undo() {
        use crate::live_sync::{PreviewLyricGeometry, PreviewLyricWord};

        let mut harness = Harness::new();
        let mut line = LyricsLine::new(0.0, "Una frase");
        line.words = vec![LyricsWord::new(0.0, 0.5, "Una "), LyricsWord::new(0.5, 0.5, "frase")];
        harness.state.document.lyrics.main = vec![line];
        let original = harness.state.document.lyrics.clone();
        let texture = harness.context.load_texture(
            "lyrics-hit-test-frame",
            egui::ColorImage::new([8, 8], Color32::BLACK),
            egui::TextureOptions::NEAREST,
        );
        let texture_id = texture.id();
        let sync = &mut harness.state.live_sync;
        sync.texture = Some(texture);
        sync.is_connected_unity = true;
        (sync.status.width, sync.status.height) = sync.render_size;
        sync.status.lyric_geometry = Some(PreviewLyricGeometry {
            line_index: 0,
            reference_span_x: 1920.0,
            reference_span_y: 1080.0,
            words: vec![PreviewLyricWord {
                word_index: 1,
                left: 0.66,
                top: 0.32,
                right: 0.74,
                bottom: 0.38,
                anchor_x: 1344.0,
                anchor_y: 378.0,
            }],
        });

        harness.frame(vec![]);
        let shapes = harness.frame(vec![]);
        let frame = shapes.iter().find_map(|shape| match shape {
            Shape::Mesh(mesh) if mesh.texture_id == texture_id => Some(mesh.calc_bounds()),
            _ => None,
        }).expect("preview frame");
        let start = frame.min + frame.size() * vec2(0.70, 0.35);
        let end = start + frame.size() * vec2(0.10, 0.20);
        harness.click(start);
        assert_eq!(harness.state.selected_lyrics_word, Some(1));
        assert_eq!(harness.state.document.lyrics, original);

        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        harness.frame(vec![Event::PointerMoved(start), button(start, true)]);
        harness.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(harness.state.document.lyrics, original);
        let draft = preview_document_with_word_drag(&harness.context, &harness.state.document).unwrap();
        let position = draft.lyrics.main[0].words[1].position.unwrap();
        assert!((position.x - 1536.0).abs() < 0.1);
        assert!((position.y - 594.0).abs() < 0.1);
        assert_eq!(draft.lyrics.main[0].words[0], original.main[0].words[0]);
        assert!(!harness.state.history.can_undo());

        harness.frame(vec![button(end, false)]);
        assert_eq!(harness.state.document.lyrics, draft.lyrics);
        assert!(!harness.context.wants_keyboard_input());
        assert!(harness.state.undo());
        assert_eq!(harness.state.document.lyrics, original);
        assert!(!harness.state.history.can_undo());

        harness.frame(vec![button(start, true), Event::PointerMoved(end), button(end, false)]);
        assert_eq!(harness.state.document.lyrics, draft.lyrics);
        assert!(harness.state.undo());
        assert_eq!(harness.state.document.lyrics, original);
    }

    #[test]
    fn phrase_text_updates_its_single_timed_segment_and_preview_export() {
        use editor_core::document::{LyricAnimSet, LyricAnimSpec};

        let mut app = Harness::new();
        let mut line = LyricsLine::new(18.39333, "Letra corregida");
        let mut segment = LyricsWord::new(line.time, 4.975544, "Nueva frase");
        segment.anim = Some(LyricAnimSet {
            r#in: vec![LyricAnimSpec { anim_type: "fade".into(), ..Default::default() }],
            ..Default::default()
        });
        line.words.push(segment);
        app.state.document.lyrics.main.push(line.clone());
        app.state.selected_lyrics_line = Some(0);

        let repair = app.button("Actualizar texto del segmento");
        app.click(repair);
        let mut expected = line.clone();
        expected.words[0].text.clone_from(&expected.text);
        assert_eq!(app.state.document.lyrics.main[0], expected);
        app.state.undo();
        assert_eq!(app.state.document.lyrics.main[0], line);

        app.frame(vec![]);
        app.context.memory_mut(|m| m.request_focus(egui::Id::new("lyrics_phrase_text")));
        app.frame(vec![Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers { ctrl: true, command: true, ..Modifiers::default() },
        }]);
        app.frame(vec![Event::Text("Texto para Unity".into())]);
        expected.text = "Texto para Unity".into();
        expected.words[0].text.clone_from(&expected.text);
        assert_eq!(app.state.document.lyrics.main[0], expected);
        let exported = editor_formats::convert_document_to_beat_file(&app.state.document);
        assert_eq!(exported.lyrics[0].words[0].text, expected.text);
        app.state.undo();
        assert_eq!(app.state.document.lyrics.main[0], line);
    }

    #[test]
    fn lyric_ui_add_split_and_merge_are_undoable() {
        let mut app = Harness::new();
        let button = app.button("+ Añadir Línea");
        app.click(button);
        assert_eq!(app.state.document.lyrics.main.len(), 1);
        assert_eq!(app.state.document.lyrics.main[0].words.len(), 2);
        app.state.selected_lyrics_word = Some(0);
        let button = app.button("Dividir sílaba");
        app.click(button);
        assert_eq!(app.state.document.lyrics.main[0].words.len(), 3);
        app.state.undo();
        assert_eq!(app.state.document.lyrics.main[0].words.len(), 2);
        app.state.selected_lyrics_word = Some(1);
        let button = app.button("Dividir frase aquí");
        app.click(button);
        assert_eq!(app.state.document.lyrics.main.len(), 2);
        app.state.undo();
        assert_eq!(app.state.document.lyrics.main.len(), 1);
        app.state.undo();
        assert!(app.state.document.lyrics.main.is_empty());
    }

    #[test]
    fn default_pop_toggle_is_undoable_without_editing_the_words() {
        let mut app = Harness::new();
        let button = app.button("+ Añadir Línea");
        app.click(button);
        let before = app.state.document.lyrics.clone();
        let toggle = app.button("Quitar pop predeterminado");
        app.click(toggle);
        let mut expected = before.clone();
        expected.disable_default_pop = true;
        assert_eq!(app.state.document.lyrics, expected);
        app.state.undo();
        assert_eq!(app.state.document.lyrics, before);
    }

    #[test]
    fn word_animation_copies_across_the_active_track_and_undoes_in_one_step() {
        use editor_core::document::{LyricAnimSet, LyricAnimSpec, LyricOffset};

        let mut app = Harness::new();
        let animation = LyricAnimSet {
            r#in: vec![LyricAnimSpec {
                anim_type: "scatterIn".into(),
                ..Default::default()
            }],
            out: vec![LyricAnimSpec {
                anim_type: "fade".into(),
                ..Default::default()
            }],
            effects: vec![LyricAnimSpec {
                anim_type: "wave".into(),
                ..Default::default()
            }],
            scope: Some("char".into()),
            offset: Some(LyricOffset { x: 14.0, y: 2.0 }),
        };
        let mut first_line = LyricsLine::new(0.0, "Una palabra");
        first_line.words = vec![
            LyricsWord::new(0.0, 0.4, "Una"),
            LyricsWord::new(0.4, 0.5, "palabra"),
        ];
        first_line.words[0].anim = Some(animation.clone());
        first_line.words[1].anim = Some(LyricAnimSet {
            offset: Some(LyricOffset { x: -4.0, y: 3.0 }),
            ..Default::default()
        });
        let mut next_line = LyricsLine::new(2.0, "Más");
        next_line.words.push(LyricsWord::new(2.0, 0.8, "Más"));
        app.state.document.lyrics.main = vec![first_line, next_line.clone()];
        app.state.document.lyrics.translation = Some(vec![next_line]);
        app.state.selected_lyrics_line = Some(0);
        app.state.selected_lyrics_word = Some(0);
        let before = app.state.document.lyrics.clone();

        let button = app.button("Aplicar animación a todas las palabras");
        app.click(button);

        let mut expected = before.clone();
        expected.main[0].words[1].anim = Some(LyricAnimSet {
            offset: Some(LyricOffset { x: -4.0, y: 3.0 }),
            ..animation.clone()
        });
        expected.main[1].words[0].anim = Some(LyricAnimSet {
            offset: None,
            ..animation
        });
        assert_eq!(app.state.document.lyrics, expected);
        app.state.undo();
        assert_eq!(app.state.document.lyrics, before);
    }

    #[test]
    fn phrase_drag_accumulates_motion_and_records_one_undo_command() {
        let mut app = Harness::new();
        let button = app.button("+ Añadir Línea");
        app.click(button);
        let shapes = app.frame(vec![]);
        fn phrase_rect(shapes: &[Shape]) -> Option<Rect> {
            for shape in shapes {
                match shape {
                    Shape::Rect(value) if value.fill == Color32::from_rgb(87, 37, 75) => {
                        return Some(value.rect)
                    }
                    Shape::Vec(children) => {
                        if let Some(rect) = phrase_rect(children) {
                            return Some(rect);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        let phrase = phrase_rect(&shapes).expect("selected phrase block");
        let start = Pos2::new(phrase.left() + 20.0, phrase.center().y);
        app.frame(vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::default(),
            },
        ]);
        for offset in [10.0, 55.0, 110.0] {
            app.frame(vec![Event::PointerMoved(start + vec2(offset, 0.0))]);
        }
        assert_eq!(app.state.document.lyrics.main[0].time, 0.0);
        app.frame(vec![Event::PointerButton {
            pos: start + vec2(110.0, 0.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::default(),
        }]);
        assert_eq!(app.state.document.lyrics.main[0].time, 1.0);
        assert_eq!(app.state.document.lyrics.main[0].words[0].time, 1.0);
        app.state.undo();
        assert_eq!(app.state.document.lyrics.main[0].time, 0.0);
        app.state.undo();
        assert!(app.state.document.lyrics.main.is_empty());
    }

    #[test]
    fn bulk_editor_applies_plain_text_and_lrc_with_single_undo() {
        let mut app = Harness::new();
        app.state.audio.playhead_seconds = 1.5;
        let open_btn = app.button("📝 Editar / Pegar LRC…");
        app.click(open_btn);
        let ui_id = egui::Id::new("native_lyrics_editor_state");
        app.context.data_mut(|d| {
            let mut ui = d.get_temp::<LyricsUi>(ui_id).unwrap();
            ui.raw = "Primera linea\nSegunda linea".into();
            d.insert_temp(ui_id, ui);
        });
        let apply_btn = app.button("💾 Aplicar y Sincronizar Todo");
        app.click(apply_btn);
        assert_eq!(app.state.document.lyrics.main.len(), 2);
        assert_eq!(app.state.document.lyrics.main[0].text, "Primera linea");
        assert!((app.state.document.lyrics.main[0].time - 1.5).abs() < 0.01);
        assert_eq!(app.state.document.lyrics.main[1].text, "Segunda linea");
        assert!(app.state.undo());
        assert!(app.state.document.lyrics.main.is_empty());
    }
}
