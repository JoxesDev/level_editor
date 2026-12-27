//! Desktop equivalents of the web editor's file, audio and session tools.
use crate::compact::FitScreen;
use crate::{app_state::AppState, file_dialog, library, theme::*};
use editor_core::{commands::Command, document::*};
use editor_formats::{
    chart_format::{export_chart_file, load_chart_file},
    exporter::{convert_document_to_beat_file, export_beat_file},
    package::{export_package_zip, PackageMedia},
    project_format::{load_project_file, save_project_file},
};
use egui::{Context, Ui};
use editor_platform::{fs, time::Instant};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// There are no folders, windows or Unity in the browser.
pub const WEB: bool = cfg!(target_arch = "wasm32");

const OPEN_FOLDER: &str = "open_folder";
const OPEN_LEVEL: &str = "open_level";
const OPEN_SONG: &str = "open_song";
const MAIN_AUDIO: &str = "main_audio";
const STEM_AUDIO: &str = "stem_audio";
const STEM_BATCH: &str = "stem_batch";

pub struct StudioState {
    pub library: library::LibraryUi,
    /// Mixer channel waiting for the file being chosen.
    pending_stem: Option<String>,
    pub project_path: Option<PathBuf>,
    last_saved: Option<(uuid::Uuid, u64)>,
    last_autosaved: Option<(uuid::Uuid, u64)>,
    last_autosave: Instant,
    pub recovery_available: bool,
    pub mixer_open: bool,
    pub score_import: crate::score_import::ScoreImportUi,
    pub gemini_review: crate::gemini_review::ReviewUi,
    pub help_open: bool,
    metadata_draft: Option<ProjectDocument>,
}
impl StudioState {
    pub fn new() -> Self {
        Self {
            library: library::LibraryUi::default(),
            pending_stem: None,
            project_path: None,
            last_saved: None,
            last_autosaved: None,
            last_autosave: Instant::now(),
            recovery_available: false,
            mixer_open: false,
            score_import: crate::score_import::ScoreImportUi::default(),
            gemini_review: crate::gemini_review::ReviewUi::default(),
            help_open: false,
            metadata_draft: None,
        }
    }

    pub fn has_open_modal(&self) -> bool {
        self.recovery_available
            || self.help_open
            || self.score_import.open
            || self.gemini_review.open
            || self.library.open
            || self.library.save_as.is_some()
    }

    pub fn reset_for_document(&mut self) {
        self.metadata_draft = None;
        self.help_open = false;
    }
}

fn recovery_path() -> PathBuf {
    if WEB {
        return "/data/recovery.beatproj".into();
    }
    if let Some(path) = std::env::var_os("MUSICGAME_EDITOR_RECOVERY_PATH") {
        return path.into();
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("MusicGame2Ds")
        .join("LevelEditor")
        .join("recovery.beatproj")
}

/// Which saved project the recovery copy belongs to.
fn session_path() -> PathBuf {
    recovery_path().with_file_name("session.txt")
}

/// A phone closes pages without asking, so the last session just continues.
#[cfg(target_arch = "wasm32")]
pub fn discover_recovery(state: &mut AppState) {
    let path = recovery_path();
    if !fs::is_file(&path) {
        return;
    }
    match load_project_file(&path) {
        Ok(document) => {
            state.load_document(document);
            let session = fs::read_to_string(session_path()).unwrap_or_default();
            let mut lines = session.lines();
            state.studio.project_path = lines
                .next()
                .map(PathBuf::from)
                .filter(|path| fs::is_file(path));
            let tab = lines.next().and_then(|line| line.parse::<u8>().ok());
            if let Some(tab) = crate::app_state::EditorTab::ALL.into_iter().find(|t| Some(*t as u8) == tab) {
                state.active_tab = tab;
            }
            let playhead = lines.next().and_then(|line| line.parse::<f32>().ok());
            if let Some(seconds) = playhead.filter(|seconds| seconds.is_finite()) {
                state.audio.seek(seconds.max(0.0));
            }
            state.set_status("Se ha recuperado la última sesión.", COLOR_SUCCESS);
        }
        // Asking keeps autosave from replacing a copy that did not open.
        Err(_) => state.studio.recovery_available = true,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn discover_recovery(state: &mut AppState) {
    if !cfg!(test) && std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT").is_none() {
        state.studio.recovery_available = fs::is_file(recovery_path());
    }
}

/// Before replacing the open level: the recovery copy keeps its last changes.
fn keep_current(state: &mut AppState) -> Result<(), String> {
    if state.document.revision == 0 || cfg!(test) {
        return Ok(());
    }
    if WEB {
        // Recovery follows the open level there, so other work becomes a project.
        if state.studio.last_saved != Some((state.document.id, state.document.revision)) {
            save_project(state, false);
        }
        return Ok(());
    }
    save_recovery(state)
}

fn save_recovery(state: &mut AppState) -> Result<(), String> {
    state.capture_audio_settings();
    let path = recovery_path();
    write_recovery(&state.document, &path)?;
    if WEB {
        write_session(state)?;
    }
    state.studio.last_autosaved = Some((state.document.id, state.document.revision));
    state.studio.last_autosave = Instant::now();
    Ok(())
}

fn write_session(state: &AppState) -> Result<(), String> {
    let project = state.studio.project_path.clone().unwrap_or_default();
    let session = format!(
        "{}\n{}\n{}",
        project.display(),
        state.active_tab as u8,
        state.audio.playhead_seconds
    );
    fs::write(session_path(), session.as_bytes()).map_err(|error| error.to_string())
}

fn write_recovery(document: &ProjectDocument, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temporary = path.with_extension("beatproj.tmp");
    save_project_file(document, &temporary).map_err(|e| e.to_string())?;
    // A complete temporary JSON is always written before replacing recovery.
    fs::rename(&temporary, path).map_err(|e| e.to_string())?;
    Ok(())
}

fn output_latency_path() -> PathBuf {
    recovery_path().with_file_name("audio_output_latency_ms.txt")
}

/// The delay belongs to this computer's headphones, not to the project.
pub fn load_output_latency(state: &mut AppState) {
    let saved = fs::read_to_string(output_latency_path())
        .ok()
        .and_then(|text| text.trim().parse::<f32>().ok())
        .filter(|latency| latency.is_finite());
    if let Some(latency) = saved {
        state.audio.output_latency_ms =
            latency.clamp(0.0, editor_audio::player::MAX_OUTPUT_LATENCY_MS);
    }
}

fn save_output_latency(state: &mut AppState) {
    if cfg!(test) {
        return;
    }
    let path = output_latency_path();
    let saved = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, state.audio.output_latency_ms.to_string()));
    if let Err(error) = saved {
        state.set_status(
            format!("No se pudo guardar el retardo de salida: {error}"),
            COLOR_WARNING,
        );
    }
}

pub fn autosave(state: &mut AppState) {
    if cfg!(test)
        || std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT").is_some()
        || state.studio.recovery_available
    {
        return;
    }
    if state.document.revision == 0
        || state.studio.last_autosaved == Some((state.document.id, state.document.revision))
        || state.studio.last_autosave.elapsed() < Duration::from_secs(3)
    {
        return;
    }
    if let Err(error) = save_recovery(state) {
        state.set_status(
            format!("No se pudo guardar la recuperación: {error}"),
            COLOR_WARNING,
        );
        state.studio.last_autosave = Instant::now();
    }
}

pub fn save_on_exit(state: &mut AppState) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if !cfg!(test)
        && std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT").is_none()
        && !state.studio.recovery_available
        && state.document.revision > 0
    {
        if let Err(error) = save_recovery(state) {
            log::error!("No se pudo guardar recuperación al salir: {error}");
        }
    }
}

pub fn save_project(state: &mut AppState, choose_path: bool) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    let path = if !choose_path {
        state.studio.project_path.clone()
    } else {
        None
    }
    .or_else(|| {
        if !WEB {
            return file_dialog::save("Guardar proyecto", "beatproj", "level.beatproj");
        }
        if choose_path {
            state.studio.library.save_as = Some(state.document.title.clone());
            return None;
        }
        Some(library::new_path(Path::new(library::PROJECTS), &state.document.title))
    });
    if let Some(path) = path {
        write_project(state, path);
    }
}

pub fn write_project(state: &mut AppState, path: PathBuf) {
    state.capture_audio_settings();
    let saved = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .map_err(|error| error.to_string())
        .and_then(|()| {
            save_project_file(&state.document, &path).map_err(|error| error.to_string())
        });
    match saved {
        Ok(()) => {
            state.studio.project_path = Some(path);
            state.studio.last_saved = Some((state.document.id, state.document.revision));
            state.set_status("Proyecto guardado.", COLOR_SUCCESS);
            if WEB {
                // Otherwise the next session would save a second copy.
                if let Err(error) = write_session(state) {
                    state.set_status(error, COLOR_ERROR);
                }
            }
        }
        Err(error) => state.set_status(format!("Error al guardar: {error}"), COLOR_ERROR),
    }
}

pub fn open_path(state: &mut AppState, path: &Path) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    let result = if fs::is_dir(&path) {
        editor_formats::importer::load_song_folder(path)
    } else if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("beatproj"))
    {
        load_project_file(path)
    } else {
        load_chart_file(path)
    };
    match result {
        Ok(mut document) => {
            if WEB {
                library::relink(&mut document, path.parent().unwrap_or(path));
            }
            if let Err(error) = keep_current(state) {
                state.set_status(error, COLOR_ERROR);
                return;
            }
            state.load_document(document);
            state.studio.project_path = if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("beatproj"))
            {
                Some(path.into())
            } else {
                None
            };
            state.studio.last_saved = Some((state.document.id, state.document.revision));
            load_folder_stems(state);
            #[cfg(target_arch = "wasm32")]
            {
                library::release_other_songs(&state.document);
                if let Err(error) = save_recovery(state) {
                    state.set_status(error, COLOR_ERROR);
                }
            }
        }
        Err(error) => state.set_status(format!("No se pudo abrir: {error}"), COLOR_ERROR),
    }
}

pub(crate) fn load_folder_stems(state: &mut AppState) {
    let Some(folder) = state.document.source_folder.clone() else {
        return;
    };
    let Some(entries) = fs::read_dir(folder).ok() else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_audio(&path) {
            continue;
        }
        let id = editor_audio::player::stem_id_from_path(&path);
        if id != "song"
            && !state
                .audio
                .stems
                .iter()
                .any(|s| s.id == id && s.path.is_some())
        {
            let _ = state.audio.load_stem(id, &path, 0.0);
        }
    }
    state.refresh_waveform();
}

fn is_audio(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().to_ascii_lowercase().as_str(),
            "mp3" | "ogg" | "wav" | "flac" | "m4a" | "aac" | "opus"
        )
    })
}

fn load_audio(state: &mut AppState, path: &Path, id: &str) {
    if id == "song" {
        state.load_audio_file(path);
        if state.loaded_audio_path.as_deref() == Some(path) {
            state.document.audio_file = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            state.document.increment_revision();
        }
    } else {
        match state.load_audio_stem(id, path) {
            Ok(()) => state.set_status(format!("Audio de {id} cargado."), COLOR_SUCCESS),
            Err(error) => state.set_status(error, COLOR_ERROR),
        }
    }
    state.capture_audio_settings();
}

pub fn render_file_menu(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("Archivo", |ui| crate::compact::menu_body(ui, |ui| {
        if ui.button("Nuevo nivel").clicked() {
            crate::tabs::tab_ui::finish_pending_edit(state);
            if let Err(error) = keep_current(state) {
                state.set_status(error, COLOR_ERROR);
                return;
            }
            state.load_document(ProjectDocument::default());
            state.studio.project_path = None;
            ui.close_menu();
        }
        if WEB && ui.button("Mis proyectos…").clicked() {
            state.studio.library.open = true;
            ui.close_menu();
        }
        if WEB && ui.button("Abrir canción (ZIP o archivos)…").clicked() {
            file_dialog::open_many(
                OPEN_SONG,
                "Elige el ZIP de la canción, o su nivel junto con los audios",
                &[
                    "zip", "beatproj", "beat", "chart", "json", "ini", "mp3", "ogg", "wav", "flac",
                    "m4a", "aac", "opus", "png", "jpg", "jpeg", "gif", "ttf", "otf",
                ],
            );
            ui.close_menu();
        }
        if !WEB && ui.button("Abrir carpeta de canción...").clicked() {
            #[cfg(not(target_arch = "wasm32"))]
            file_dialog::open_folder(OPEN_FOLDER, "Seleccionar carpeta de la canción");
            ui.close_menu();
        }
        if !WEB && ui.button("Abrir .chart / .beat / .beatproj...").clicked() {
            file_dialog::open(OPEN_LEVEL, "Niveles", &["chart", "beat", "beatproj"]);
            ui.close_menu();
        }
        if ui.button("Cargar audio principal...").clicked() {
            file_dialog::open(MAIN_AUDIO, "Audio", file_dialog::AUDIO);
            ui.close_menu();
        }
        if ui.button("Importar partitura con audio…").clicked() {
            crate::score_import::open(state);
            ui.close_menu();
        }
        ui.separator();
        let shortcut = |label: &str, keys: &str| if WEB { label.to_owned() } else { format!("{label} ({keys})") };
        if ui.button(shortcut("Guardar", "Ctrl+S")).clicked() {
            save_project(state, false);
            ui.close_menu();
        }
        if ui.button(shortcut("Guardar como...", "Ctrl+Shift+S")).clicked() {
            save_project(state, true);
            ui.close_menu();
        }
        ui.separator();
        if !WEB && ui.button("Exportar al Juego (carpeta)...").clicked() {
            crate::tabs::tab_ui::finish_pending_edit(state);
            state.show_export_modal = true;
            ui.close_menu();
        }
        if ui.button("Exportar .chart...").clicked() {
            export_single(state, false);
            ui.close_menu();
        }
        if ui.button("Exportar .beat...").clicked() {
            export_single(state, true);
            ui.close_menu();
        }
        if ui.button("Exportar paquete ZIP...").clicked() {
            export_zip(state);
            ui.close_menu();
        }
        if ui.button("Copiar JSON .beat").clicked() {
            crate::tabs::tab_ui::finish_pending_edit(state);
            state.capture_audio_settings();
            match serde_json::to_string_pretty(&convert_document_to_beat_file(&state.document)) {
                Ok(json) => {
                    ui.output_mut(|out| out.copied_text = json);
                    state.set_status("JSON .beat copiado.", COLOR_SUCCESS);
                }
                Err(error) => state.set_status(error.to_string(), COLOR_ERROR),
            }
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Demo: ejemplo sincronizado").clicked() {
            load_demo(state, false);
            ui.close_menu();
        }
        if ui
            .button("Demo: showcase de instrumentos y efectos")
            .clicked()
        {
            load_demo(state, true);
            ui.close_menu();
        }
        if !WEB && ui.button("Recuperar guardado automático...").clicked() {
            state.studio.recovery_available = true;
            ui.close_menu();
        }
    }));
}

/// Opens what was chosen from the file menu, which has closed by then.
fn open_chosen_files(state: &mut AppState) {
    for id in [OPEN_FOLDER, OPEN_LEVEL] {
        if let Some(path) = file_dialog::take(id) {
            open_path(state, &path);
        }
    }
    if let Some(paths) = file_dialog::take_many(OPEN_SONG) {
        library::open_picked(state, &paths);
    }
    if let Some(path) = file_dialog::take(MAIN_AUDIO) {
        load_audio(state, &path, "song");
    }
    if let Some(path) = file_dialog::take(STEM_AUDIO) {
        if let Some(id) = state.studio.pending_stem.take() {
            load_audio(state, &path, &id);
        }
    }
    for path in file_dialog::take_many(STEM_BATCH).unwrap_or_default() {
        let id = editor_audio::player::stem_id_from_path(&path);
        load_audio(state, &path, id);
    }
}

/// The game reads a folder; the browser can only hand over a ZIP of it.
pub fn export_game(state: &mut AppState) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if WEB {
        export_zip(state);
    } else {
        state.show_export_modal = true;
    }
}

pub fn render_song_menu(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("Canción", |ui| {
        if ui.button("Metadatos Canción…").clicked() {
            state.show_metadata_modal = true;
            ui.close_menu();
        }
        if ui.button("Sincronización…").clicked() {
            ui.ctx()
                .data_mut(|data| data.insert_temp(egui::Id::new("show_sync_tools"), true));
            ui.close_menu();
        }
        if ui.button("Multipista…").clicked() {
            state.studio.mixer_open = true;
            ui.close_menu();
        }
    });
}

pub fn render_analysis_menu(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("Análisis", |ui| {
        if ui.button("Validar Nivel").clicked() {
            state.run_validation();
            ui.close_menu();
        }
        if ui
            .button("🎵 Auditar Melodía")
            .on_hover_text("Audita la coherencia musical entre el audio de la canción y las notas colocadas (pitch, dirección y notas sostenidas)")
            .clicked()
        {
            state.run_melody_audit();
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Revisar chart con Gemini…").clicked() {
            crate::gemini_review::open(state);
            ui.close_menu();
        }
        if !WEB && ui.button("Revisar con agente (MCP)…").clicked() {
            crate::gemini_review::open_agent(state);
            ui.close_menu();
        }
    });
}

pub fn render_view_menu(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("Vista", |ui| {
        ui.label("Escala de la interfaz");
        let current = (ui.ctx().zoom_factor() * 100.0).round() as u32;
        for percent in [90, 100, 110, 125, 150] {
            if ui.selectable_label(current == percent, format!("{percent} %")).clicked() {
                ui.ctx().set_zoom_factor(percent as f32 / 100.0);
                ui.close_menu();
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            ui.separator();
            if ui.button("Buscar actualizaciones").clicked() {
                editor_platform::web::check_updates();
                ui.close_menu();
            }
        }
        if WEB {
            return;
        }
        ui.separator();
        let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let fs_label = if full {
            "Salir de pantalla completa (F11)"
        } else {
            "Pantalla completa (F11)"
        };
        if ui.button(fs_label).clicked() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
            ui.close_menu();
        }
        if ui.button("Atajos de teclado").clicked() {
            state.studio.help_open = true;
            ui.close_menu();
        }
    });
}

fn export_single(state: &mut AppState, beat: bool) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    state.capture_audio_settings();
    let extension = if beat { "beat" } else { "chart" };
    if let Some(path) = file_dialog::save("Nivel", extension, &format!("notes.{extension}")) {
        let result = if beat {
            export_beat_file(&state.document, &path).map_err(|error| error.to_string())
        } else {
            export_chart_file(&state.document, &path).map_err(|error| error.to_string())
        };
        match result.and_then(|()| file_dialog::deliver(&path)) {
            Ok(()) => state.set_status("Nivel exportado.", COLOR_SUCCESS),
            Err(error) => state.set_status(error, COLOR_ERROR),
        }
    }
}

fn zip_name(state: &AppState) -> String {
    if !WEB {
        return "song.zip".into();
    }
    // Several songs end up together in the phone's Files app.
    library::new_path(Path::new("/export"), &state.document.title)
        .with_extension("zip")
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn export_zip(state: &mut AppState) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    state.capture_audio_settings();
    let Some(path) = file_dialog::save("Paquete Unity", "zip", &zip_name(state)) else {
        return;
    };
    let mut media: Vec<PackageMedia> = state
        .audio
        .stems
        .iter()
        .filter_map(|stem| {
            stem.path.as_ref().map(|p| PackageMedia {
                source_path: p.clone(),
                archive_name: if stem.id == "song" {
                    state.document.audio_file.clone()
                } else {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                },
            })
        })
        .collect();
    if let (Some(folder), Some(cover)) = (&state.document.source_folder, &state.document.cover_file)
    {
        let source = folder.join(cover);
        if fs::is_file(&source) {
            media.push(PackageMedia {
                source_path: source,
                archive_name: cover.clone(),
            });
        }
    }
    let exported = export_package_zip(&state.document, &media, &path)
        .map_err(|error| error.to_string())
        .and_then(|()| file_dialog::deliver(&path));
    match exported {
        Ok(()) => state.set_status(
            "Paquete ZIP exportado con niveles, configuración, audio e imagen de fondo.",
            COLOR_SUCCESS,
        ),
        Err(error) => state.set_status(error.to_string(), COLOR_ERROR),
    }
}

pub fn load_demo(state: &mut AppState, showcase: bool) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if let Err(error) = keep_current(state) {
        state.set_status(error, COLOR_ERROR);
        return;
    }
    let mut doc = ProjectDocument {
        title: if showcase {
            "Showcase nativo"
        } else {
            "Ejemplo sincronizado"
        }
        .into(),
        artist: "MusicGame2Ds".into(),
        ..Default::default()
    };
    doc.tracks.clear();
    for instrument in if showcase {
        vec!["Single", "Bass", "Drums", "Keyboard"]
    } else {
        vec!["Keyboard"]
    } {
        let mut track = Track::new(format!("Expert{instrument}"));
        for beat in 0..32 {
            let tick = beat * 192;
            track.notes.push(Note::new_tap(tick, (beat % 5) as u32));
            if showcase && beat % 4 == 0 {
                track
                    .notes
                    .push(Note::new_hold(tick, ((beat + 2) % 5) as u32, 288));
            }
        }
        track.star_power_phrases.push(StarPowerPhrase {
            id: uuid::Uuid::new_v4(),
            tick: 1536,
            length: 1536,
        });
        doc.tracks.push(track);
    }
    if showcase {
        doc.events.extend([
            ChartEvent::new(768, "bg.rain.start"),
            ChartEvent::new(1536, "bg.color=#7849e8"),
            ChartEvent::new(3072, "bg.particles.start"),
            ChartEvent::new(4608, "bg.rain.stop"),
            ChartEvent::new(6144, "bg.particles.stop"),
        ]);
        doc.lyrics.main.push(LyricsLine { anim: None,
            time: 2.0,
            text: "Vista nativa del juego".into(),
            words: vec![
                LyricsWord::new(2.0, 0.5, "Vista"),
                LyricsWord::new(2.5, 0.5, "nativa"),
                LyricsWord::new(3.0, 0.5, "del juego"),
            ],
        });
    }
    state.load_document(doc);
    state.studio.project_path = None;
}

pub fn render_transport(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("⚙", |ui| crate::compact::menu_body(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Volumen:");
            let mut vol = state.audio.volume;
            if ui.add(egui::Slider::new(&mut vol, 0.0..=1.0)).changed() {
                state.audio.set_volume(vol);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Velocidad del audio:");
            let mut speed = state.audio.playback_speed;
            if ui
                .add(egui::Slider::new(&mut speed, 0.25..=2.0).suffix("x"))
                .changed()
            {
                state.audio.set_speed(speed);
            }
        });
        ui.horizontal(|ui| {
            for rate in [0.5, 0.75, 1.0, 1.25] {
                if ui
                    .selectable_label(
                        (state.audio.playback_speed - rate).abs() < 0.001,
                        format!("{rate}x"),
                    )
                    .clicked()
                {
                    state.audio.set_speed(rate);
                }
            }
        });
        ui.checkbox(&mut state.audio.metronome_enabled, "Metrónomo (M)");
        ui.add(
            egui::Slider::new(&mut state.audio.metronome_volume, 0.0..=1.0)
                .text("Volumen metrónomo"),
        );
        ui.horizontal(|ui| {
            ui.label("Retardo de salida:");
            let response = ui
                .add(
                    egui::DragValue::new(&mut state.audio.output_latency_ms)
                        .range(0.0..=editor_audio::player::MAX_OUTPUT_LATENCY_MS)
                        .speed(1.0)
                        .max_decimals(0)
                        .suffix(" ms"),
                )
                .on_hover_text(
                    "Si oyes la música después de que la nota llegue a la línea, súbelo hasta que coincidan. Los auriculares Bluetooth suelen necesitarlo; con cable déjalo en 0.",
                );
            if response.drag_stopped() || response.lost_focus() {
                save_output_latency(state);
            }
        });
        let tick = state.timing.seconds_to_tick(state.audio.playhead_seconds);
        let step = state.snap.ticks_per_step(state.document.resolution);
        ui.horizontal(|ui| {
            if ui.button("Pulso anterior").clicked() {
                state
                    .audio
                    .seek(state.timing.tick_to_seconds((tick - step).max(0)));
            }
            if ui.button("Siguiente pulso").clicked() {
                state.audio.seek(state.timing.tick_to_seconds(tick + step));
            }
        });
        ui.separator();
        let loop_id = egui::Id::new("transport_loop_draft");
        let mut range = state.audio.loop_range.unwrap_or_else(|| {
            ui.ctx()
                .data(|data| data.get_temp::<(f32, f32)>(loop_id).unwrap_or((0.0, 4.0)))
        });
        let mut enabled = state.audio.loop_range.is_some();
        ui.checkbox(&mut enabled, "Bucle A/B");
        ui.horizontal(|ui| {
            ui.label("A (s)");
            ui.add(
                egui::DragValue::new(&mut range.0)
                    .range(0.0..=86400.0)
                    .speed(0.05),
            );
            if ui.button("A = cursor").clicked() {
                range.0 = state.audio.playhead_seconds;
            }
        });
        ui.horizontal(|ui| {
            ui.label("B (s)");
            ui.add(
                egui::DragValue::new(&mut range.1)
                    .range(0.0..=86400.0)
                    .speed(0.05),
            );
            if ui.button("B = cursor").clicked() {
                range.1 = state.audio.playhead_seconds;
            }
        });
        state
            .audio
            .set_loop(if enabled { Some(range) } else { None });
        ui.ctx().data_mut(|data| data.insert_temp(loop_id, range));
    }));
}

/// Hands every beat of the song to the audio engine, following tempo and meter.
pub fn schedule_metronome(state: &mut AppState) {
    // Bounds the work for charts with absurd tempos.
    const MAX_CLICKS: usize = 50_000;
    if !state.audio.metronome_enabled {
        return;
    }
    // Without audio the transport has no end, so keep some beats ahead of it.
    let end = state
        .audio
        .duration_seconds
        .max(((state.audio.playhead_seconds / 30.0).floor() + 2.0) * 30.0);
    let clicks = editor_timing::meter::beats(
        state.timing.seconds_to_tick(end),
        state.document.resolution,
        &state.document.time_signatures,
    )
    .take(MAX_CLICKS)
    .map(|(tick, accent)| editor_audio::MetronomeClick {
        seconds: f64::from(state.timing.tick_to_seconds(tick)),
        accent,
    })
    .collect();
    state.audio.set_metronome_clicks(clicks);
}

pub fn shortcuts(ctx: &Context, state: &mut AppState) {
    let dropped = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .filter_map(|f| f.path.clone())
            .collect::<Vec<_>>()
    });
    for path in dropped {
        if fs::is_dir(&path) {
            open_path(state, &path);
        } else if is_audio(&path) {
            load_audio(state, &path, editor_audio::player::stem_id_from_path(&path));
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            match ext_lower.as_str() {
                "beatproj" | "beat" | "chart" => open_path(state, &path),
                "png" | "jpg" | "jpeg" | "gif" => {
                    let old = state.document.background_file.clone();
                    let new = path.to_string_lossy().into_owned();
                    state.history.execute(
                        Command::SetBackgroundFile { old, new },
                        &mut state.document,
                    );
                    state.set_status("Imagen de fondo actualizada.", COLOR_SUCCESS);
                }
                "ttf" | "otf" => {
                    let old = state.document.font_file.clone();
                    let new = path.to_string_lossy().into_owned();
                    state
                        .history
                        .execute(Command::SetFontFile { old, new }, &mut state.document);
                    state.set_status("Fuente actualizada.", COLOR_SUCCESS);
                }
                _ => {
                    state.set_status(
                        format!(
                            "Formato no soportado al arrastrar: {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        COLOR_WARNING,
                    );
                }
            }
        } else {
            state.set_status("Archivo arrastrado sin extensión reconocida.", COLOR_WARNING);
        }
    }

    if ctx.wants_keyboard_input() {
        return;
    }
    if let Some(shift) =
        ctx.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::S)).then_some(i.modifiers.shift))
    {
        save_project(state, shift);
    }
    if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
    }
    if state.has_open_modal() {
        return;
    }
    if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::M)) {
        state.audio.metronome_enabled = !state.audio.metronome_enabled;
    }
    if ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::W)) {
        state.audio.stop();
    }
}

pub fn render_windows(ctx: &Context, state: &mut AppState) {
    open_chosen_files(state);
    if WEB {
        library::render(ctx, state);
    }
    crate::score_import::render(ctx, state);
    crate::gemini_review::render(ctx, state);
    if state.studio.mixer_open {
        render_mixer(ctx, state);
    }
    if state.studio.help_open {
        egui::Window::new("Atajos de teclado")
            .open(&mut state.studio.help_open)
            .resizable(true)
            .default_width(560.0)
            .fit(ctx).show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(450.0)
                    .show(ui, |ui| {
                        for (keys, description) in [
                            ("Espacio / W", "Reproducir, pausar / detener"),
                            ("Ctrl+S", "Guardar proyecto"),
                            ("Ctrl+Z / Ctrl+Y", "Deshacer / rehacer"),
                            ("Ctrl+A / Esc", "Seleccionar todo / quitar selección"),
                            (
                                "Ctrl+C / X / V / D",
                                "Copiar / cortar / pegar / duplicar notas",
                            ),
                            ("1..5 / A S J K L", "Colocar notas en los cinco carriles (también A S D F G)"),
                            ("Flechas izquierda/derecha", "Mover notas de carril"),
                            ("Shift+izquierda/derecha", "Mover notas en el tiempo"),
                            ("Alt+izquierda/derecha", "Mover toda la pista de carril"),
                            ("Arriba / abajo", "Mover cursor según cuadrícula"),
                            ("Shift+arrastrar", "Seleccionar por recuadro"),
                            ("Rueda / Ctrl+rueda", "Mover cursor / zoom"),
                            ("Supr / Retroceso", "Borrar selección"),
                            ("Q", "Cuantizar la selección a la cuadrícula"),
                            ("Clic derecho", "Menú de edición de notas"),
                            ("Arrastrar la cola", "Cambiar la duración del hold"),
                            ("M / F11", "Metrónomo / pantalla completa"),
                        ] {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(keys);
                                ui.label(description);
                            });
                        }
                    });
            });
    }
    if state.studio.recovery_available {
        let mut restore = false;
        let mut dismiss = false;
        egui::Window::new("Recuperación del editor").collapsible(false).resizable(false).fit(ctx).show(ctx,|ui|{
            ui.label("Hay una copia local de recuperación. Puedes abrirla o continuar con el nivel actual.");
            ui.horizontal(|ui|{restore=ui.button("Recuperar proyecto").clicked();dismiss=ui.button("Continuar con el actual").clicked();});
        });
        if restore {
            let path = recovery_path();
            match load_project_file(&path) {
                Ok(doc) => {
                    state.load_document(doc);
                    state.studio.project_path = None;
                    state.studio.recovery_available = false;
                }
                Err(error) => {
                    state.set_status(error.to_string(), COLOR_ERROR);
                    state.studio.recovery_available = false;
                }
            }
        }
        if dismiss {
            state.studio.recovery_available = false;
        }
    }
}

fn render_mixer(ctx: &Context, state: &mut AppState) {
    let mut open = true;
    let mut changed = false;
    let mut load = None;
    let mut remove = None;
    let mut wave = None;
    let mut batch = false;
    egui::Window::new("Mezclador multipista")
        .open(&mut open)
        .default_size([670.0, 460.0])
        .resizable(true)
        .fit(ctx).show(ctx, |ui| {
            ui.label("Los ocho audios comparten posición, reproducción y velocidad.");
            batch = ui.button("Cargar varios audios...").clicked();
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() * 0.6).max(180.0))
                .show(ui, |ui| {
                    for stem in &mut state.audio.stems {
                        ui.push_id(&stem.id, |ui| {
                            ui.separator();
                            ui.strong(&stem.name);
                            ui.label(
                                stem.path
                                    .as_ref()
                                    .map(|p| {
                                        p.file_name()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .into_owned()
                                    })
                                    .unwrap_or_else(|| "Sin audio".into()),
                            );
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Cargar").clicked() {
                                    load = Some(stem.id.clone());
                                }
                                changed |= ui.checkbox(&mut stem.muted, "Mute").changed();
                                changed |= ui.checkbox(&mut stem.solo, "Solo").changed();
                                changed |= ui
                                    .add(
                                        egui::Slider::new(&mut stem.volume, 0.0..=1.0)
                                            .text("Volumen"),
                                    )
                                    .changed();
                                if ui
                                    .add_enabled(stem.path.is_some(), egui::Button::new("Onda"))
                                    .clicked()
                                {
                                    wave = Some(stem.id.clone());
                                }
                                if ui
                                    .add_enabled(stem.path.is_some(), egui::Button::new("Quitar"))
                                    .clicked()
                                {
                                    remove = Some(stem.id.clone());
                                }
                            });
                        });
                    }
                });
            if let Some(error) = &state.audio.last_error {
                ui.colored_label(COLOR_ERROR, error);
            }
        });
    state.studio.mixer_open = open;
    if let Some(id) = load {
        state.studio.pending_stem = Some(id);
        file_dialog::open(STEM_AUDIO, "Audio", file_dialog::AUDIO);
    }
    if batch {
        file_dialog::open_many(STEM_BATCH, "Audio", file_dialog::AUDIO);
    }
    if let Some(id) = remove {
        state.remove_audio_stem(&id);
        changed = true;
    }
    if let Some(id) = wave {
        match state.select_waveform_stem(&id) {
            Ok(()) => ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new(crate::tabs::tab_notes::WAVEFORM_VISIBILITY_ID), true);
            }),
            Err(error) => state.set_status(error.to_string(), COLOR_ERROR),
        }
    }
    if changed {
        state.audio.refresh_mix();
        state.capture_audio_settings();
    }
}

pub fn render_metadata(ctx: &Context, state: &mut AppState) {
    if !state.show_metadata_modal {
        state.studio.metadata_draft = None;
        return;
    }
    let mut draft = state
        .studio
        .metadata_draft
        .take()
        .filter(|d| d.id == state.document.id)
        .unwrap_or_else(|| state.document.clone());
    let mut open = true;
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new("Ajustes y Metadatos de la Canción").open(&mut open).default_width(530.0).resizable(true).fit(ctx).show(ctx,|ui|{
        // Keep actions outside the scrolling body when a font sample or image
        // makes the metadata taller than the window.
        ui.horizontal(|ui|{apply=ui.button("Guardar cambios").clicked();cancel=ui.button("Cancelar").clicked();});
        ui.separator();
        egui::ScrollArea::vertical().max_height((ctx.screen_rect().height()*0.65).max(240.0)).show(ui,|ui|{
            ui.strong("Fuente para letras y HUD");
            if let Some(path) = crate::font_settings::render_picker(ui, &draft) {
                draft.font_file = path;
            }
            ui.separator();
            egui::Grid::new("song_metadata_fields").num_columns(2).spacing([16.0,8.0]).show(ui,|ui|{
                for (label,value) in [("Título",&mut draft.title),("Artista",&mut draft.artist),("Álbum",&mut draft.song_metadata.album),("Género",&mut draft.song_metadata.genre),("Año",&mut draft.song_metadata.year),("Autor del nivel",&mut draft.song_metadata.charter),("Audio principal",&mut draft.audio_file),("Color del fondo (#hex)",&mut draft.theme_color),("Color de elementos (#hex)",&mut draft.elements_color)]{ui.label(label);ui.text_edit_singleline(value);ui.end_row();}
                ui.label("Dificultad");ui.add(egui::DragValue::new(&mut draft.song_metadata.difficulty).range(0..=10));ui.end_row();
                ui.label("Preview inicio (s)");ui.add(egui::DragValue::new(&mut draft.song_metadata.preview_start).range(0.0..=86400.0).speed(0.1));ui.end_row();
                ui.label("Preview fin (s)");ui.add(egui::DragValue::new(&mut draft.song_metadata.preview_end).range(0.0..=86400.0).speed(0.1));ui.end_row();
                ui.label("Resolución (ticks por negra)");ui.add(egui::DragValue::new(&mut draft.resolution).range(48..=768));ui.end_row();
                ui.label("Offset (s)");ui.add(egui::DragValue::new(&mut draft.offset).speed(0.01));ui.end_row();
            });
            ui.label("Cambiar resolución reinterpreta los ticks existentes. Usa Sincronización para editar BPM y compases.");
            ui.separator();
            ui.strong("Imagen de fondo del nivel");
            if let Some(path) = crate::background::render_picker(ui, &draft) {
                draft.background_file = path;
            }
        });
    });
    if apply {
        let old = state.document.clone();
        // Keep edits made in another panel while this metadata draft was open.
        let mut new = old.clone();
        new.title = draft.title;
        new.artist = draft.artist;
        new.audio_file = draft.audio_file;
        new.background_file = draft.background_file;
        new.font_file = draft.font_file;
        new.theme_color = draft.theme_color;
        new.elements_color = draft.elements_color;
        new.resolution = draft.resolution;
        new.offset = draft.offset;
        new.song_metadata = draft.song_metadata;
        if old != new {
            state.history.execute(
                Command::ReplaceDocument {
                    old: Box::new(old),
                    new: Box::new(new),
                },
                &mut state.document,
            );
            state.refresh_timing();
        }
        state.show_metadata_modal = false;
    } else if !open || cancel {
        state.show_metadata_modal = false;
    } else {
        state.studio.metadata_draft = Some(draft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_replaces_complete_json_without_touching_user_session() {
        let dir = std::env::temp_dir().join(format!("beat-recovery-{}", uuid::Uuid::new_v4()));
        let path = dir.join("recovery.beatproj");
        let mut document = ProjectDocument {
            title: "Primera versión".into(),
            ..Default::default()
        };
        write_recovery(&document, &path).unwrap();
        document.title = "Segunda versión".into();
        document.increment_revision();
        write_recovery(&document, &path).unwrap();
        let restored = load_project_file(&path).unwrap();
        assert_eq!(restored.title, "Segunda versión");
        assert_eq!(restored.revision, document.revision);
        assert!(!path.with_extension("beatproj.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
