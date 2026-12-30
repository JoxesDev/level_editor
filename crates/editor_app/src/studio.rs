//! Desktop equivalents of the web editor's file, audio and session tools.
use crate::{
    app_state::AppState,
    project_browser::BrowserUi,
    project_library::{write_atomic, ProjectLibrary},
    theme::*,
};
use editor_core::{commands::Command, document::*};
use editor_formats::{
    chart_format::{export_chart_file, load_chart_file},
    exporter::{convert_document_to_beat_file, export_beat_file},
    package::{export_package_zip, PackageMedia},
    project_format::{load_project_file, save_project_file},
};
use egui::{Context, Ui};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub struct StudioState {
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
    pub library: ProjectLibrary,
    pub browser: BrowserUi,
    /// Project change waiting for the user to save or discard an external file.
    pending_action: Option<ProjectAction>,
}

/// Every way of replacing the open project from the interface.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectAction {
    New,
    Open(PathBuf),
    Demo { showcase: bool },
}

impl StudioState {
    pub fn new() -> Self {
        Self {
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
            library: ProjectLibrary::new(ProjectLibrary::default_root()),
            browser: BrowserUi::default(),
            pending_action: None,
        }
    }

    pub fn has_open_modal(&self) -> bool {
        self.recovery_available
            || self.pending_action.is_some()
            || self.browser.open
            || self.help_open
            || self.score_import.open
            || self.gemini_review.open
    }

    pub fn reset_for_document(&mut self) {
        self.metadata_draft = None;
        self.help_open = false;
    }
}

fn recovery_path() -> PathBuf {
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

pub fn discover_recovery(state: &mut AppState) {
    if !cfg!(test) && std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT").is_none() {
        let path = recovery_path();
        state.studio.recovery_available =
            path.is_file() && !state.studio.library.recovery_is_redundant(&path);
    }
}

fn save_recovery(state: &mut AppState) -> Result<(), String> {
    state.capture_audio_settings();
    let path = recovery_path();
    write_atomic(&state.document, &path)?;
    state.studio.last_autosaved = Some((state.document.id, state.document.revision));
    state.studio.last_autosave = Instant::now();
    Ok(())
}

fn is_saved(state: &AppState) -> bool {
    state.studio.last_saved == Some((state.document.id, state.document.revision))
}

/// The open project is a file the user keeps outside the library.
fn is_external(state: &AppState) -> bool {
    state
        .studio
        .project_path
        .as_ref()
        .is_some_and(|path| !state.studio.library.contains(path))
}

fn save_to_library(state: &mut AppState) -> Result<(), String> {
    state.capture_audio_settings();
    let path = state
        .studio
        .project_path
        .clone()
        .unwrap_or_else(|| state.studio.library.new_project_path());
    write_atomic(&state.document, &path)?;
    state.studio.project_path = Some(path);
    state.studio.last_saved = Some((state.document.id, state.document.revision));
    Ok(())
}

/// Keep unsaved work: library projects are saved in place, while files outside
/// the library are only overwritten by an explicit save.
pub fn preserve_current(state: &mut AppState) -> Result<(), String> {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if state.document.revision == 0 || is_saved(state) {
        Ok(())
    } else if is_external(state) {
        if cfg!(test) {
            return Ok(());
        }
        save_recovery(state)
    } else {
        save_to_library(state)
    }
}

pub fn autosave(state: &mut AppState) {
    if cfg!(test) || std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT").is_some() {
        return;
    }
    let external = is_external(state);
    if state.document.revision == 0
        || is_saved(state)
        || state.studio.last_autosave.elapsed() < Duration::from_secs(3)
        || external
            && (state.studio.recovery_available
                || state.studio.last_autosaved
                    == Some((state.document.id, state.document.revision)))
    {
        return;
    }
    let result = if external {
        save_recovery(state)
    } else {
        save_to_library(state)
    };
    if let Err(error) = result {
        state.set_status(
            format!("No se pudo guardar automáticamente: {error}"),
            COLOR_WARNING,
        );
    }
    state.studio.last_autosave = Instant::now();
}

pub fn save_on_exit(state: &mut AppState) {
    if cfg!(test)
        || std::env::var_os("MUSICGAME_EDITOR_SCREENSHOT").is_some()
        || is_external(state) && state.studio.recovery_available
    {
        return;
    }
    if let Err(error) = preserve_current(state) {
        log::error!("No se pudo guardar el proyecto al salir: {error}");
    }
}

pub fn save_project(state: &mut AppState, choose_path: bool) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if !choose_path && !is_external(state) {
        match save_to_library(state) {
            Ok(()) => state.set_status("Proyecto guardado en Mis proyectos.", COLOR_SUCCESS),
            Err(error) => state.set_status(format!("Error al guardar: {error}"), COLOR_ERROR),
        }
        return;
    }
    let path = if !choose_path {
        state.studio.project_path.clone()
    } else {
        rfd::FileDialog::new()
            .set_title("Guardar proyecto")
            .add_filter("Proyecto Beat", &["beatproj"])
            .set_file_name("level.beatproj")
            .save_file()
    };
    let Some(path) = path else {
        return;
    };
    state.capture_audio_settings();
    match save_project_file(&state.document, &path) {
        Ok(()) => {
            state.set_status("Proyecto guardado.", COLOR_SUCCESS);
            link_external(state, &path);
            state.studio.project_path = Some(path);
            state.studio.last_saved = Some((state.document.id, state.document.revision));
        }
        Err(error) => state.set_status(format!("Error al guardar: {error}"), COLOR_ERROR),
    }
}

fn link_external(state: &mut AppState, path: &Path) {
    if let Err(error) = state.studio.library.link_external(path) {
        state.set_status(
            format!("No se pudo añadir el archivo a Mis proyectos: {error}"),
            COLOR_WARNING,
        );
    }
}

/// Replace the open project, asking first when that would leave an external
/// file with unsaved changes. Library projects are saved automatically.
pub fn request_action(state: &mut AppState, action: ProjectAction) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if state.document.revision > 0 && is_external(state) && !is_saved(state) {
        state.studio.pending_action = Some(action);
    } else {
        perform_action(state, action);
    }
}

fn perform_action(state: &mut AppState, action: ProjectAction) {
    match action {
        ProjectAction::New => new_project(state),
        ProjectAction::Open(path) => open_path(state, &path),
        ProjectAction::Demo { showcase } => load_demo(state, showcase),
    }
}

/// Leave the external file as it is. The recovery copy still holds the changes
/// for the menu, but it is not offered again at startup.
fn discard_changes(state: &mut AppState) {
    if let Err(error) = preserve_current(state)
        .and_then(|()| state.studio.library.dismiss_recovery(&recovery_path()))
    {
        log::warn!("No se pudo conservar la copia descartada: {error}");
    }
    state.studio.last_saved = Some((state.document.id, state.document.revision));
}

fn new_project(state: &mut AppState) {
    if let Err(error) = preserve_current(state) {
        state.set_status(error, COLOR_ERROR);
        return;
    }
    start_untitled(state, ProjectDocument::default());
    // An empty level has no audio yet; that is not a loading problem.
    state.set_status(
        "Nivel nuevo. Añade la canción con Archivo > Cargar audio principal.",
        COLOR_ACCENT_TEAL,
    );
}

/// Show a document that has no project file until it is edited or saved.
pub fn start_untitled(state: &mut AppState, document: ProjectDocument) {
    state.load_document(document);
    state.studio.project_path = None;
    state.studio.last_saved = Some((state.document.id, state.document.revision));
    state.studio.browser.enter_editor();
}

pub fn open_path(state: &mut AppState, path: &Path) {
    // Save first: the requested file may be the project that is already open.
    if let Err(error) = preserve_current(state) {
        state.set_status(error, COLOR_ERROR);
        return;
    }
    let is_project = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("beatproj"));
    let result = if path.is_dir() {
        editor_formats::importer::load_song_folder(path)
    } else if is_project {
        load_project_file(path)
    } else {
        load_chart_file(path)
    };
    match result {
        Ok(document) => {
            start_untitled(state, document);
            if is_project {
                state.studio.project_path = Some(path.into());
                link_external(state, path);
            }
            load_folder_stems(state);
        }
        Err(error) => state.set_status(format!("No se pudo abrir: {error}"), COLOR_ERROR),
    }
}

fn restore_recovery(state: &mut AppState, path: &Path) {
    // Read it before preserving the open project, which may replace this file.
    let result = load_project_file(path)
        .map_err(|error| error.to_string())
        .and_then(|document| preserve_current(state).map(|()| document));
    match result {
        Ok(document) => {
            start_untitled(state, document);
            // Not saved anywhere yet, so the next autosave adds it to the library.
            state.studio.last_saved = None;
        }
        Err(error) => state.set_status(error, COLOR_ERROR),
    }
}

pub(crate) fn load_folder_stems(state: &mut AppState) {
    let Some(folder) = state.document.source_folder.clone() else {
        return;
    };
    let Some(entries) = std::fs::read_dir(folder).ok() else {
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

pub fn pick_song_folder(state: &mut AppState) {
    if let Some(folder) = rfd::FileDialog::new()
        .set_title("Seleccionar carpeta de la canción")
        .pick_folder()
    {
        request_action(state, ProjectAction::Open(folder));
    }
}

pub fn pick_level_file(state: &mut AppState) {
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("Niveles", &["chart", "beat", "beatproj"])
        .pick_file()
    {
        request_action(state, ProjectAction::Open(path));
    }
}

pub fn render_file_menu(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("Archivo", |ui| {
        if ui.button("Mis proyectos…").clicked() {
            crate::project_browser::open(state);
            ui.close_menu();
        }
        if ui.button("Nuevo nivel").clicked() {
            request_action(state, ProjectAction::New);
            ui.close_menu();
        }
        if ui.button("Abrir carpeta de canción...").clicked() {
            pick_song_folder(state);
            ui.close_menu();
        }
        if ui.button("Abrir .chart / .beat / .beatproj...").clicked() {
            pick_level_file(state);
            ui.close_menu();
        }
        if ui.button("Cargar audio principal...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio", &["mp3", "ogg", "wav", "flac", "m4a"])
                .pick_file()
            {
                load_audio(state, &path, "song");
            }
            ui.close_menu();
        }
        if ui.button("Importar partitura con audio…").clicked() {
            crate::score_import::open(state);
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Guardar (Ctrl+S)").clicked() {
            save_project(state, false);
            ui.close_menu();
        }
        if ui.button("Guardar como... (Ctrl+Shift+S)").clicked() {
            save_project(state, true);
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Exportar al Juego (carpeta)...").clicked() {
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
            request_action(state, ProjectAction::Demo { showcase: false });
            ui.close_menu();
        }
        if ui
            .button("Demo: showcase de instrumentos y efectos")
            .clicked()
        {
            request_action(state, ProjectAction::Demo { showcase: true });
            ui.close_menu();
        }
        if ui.button("Recuperar guardado automático...").clicked() {
            state.studio.recovery_available = true;
            ui.close_menu();
        }
    });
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
        if ui.button("Revisar con agente (MCP)…").clicked() {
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
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("Nivel", &[extension])
        .set_file_name(format!("notes.{extension}"))
        .save_file()
    {
        let result = if beat {
            export_beat_file(&state.document, &path).map_err(|error| error.to_string())
        } else {
            export_chart_file(&state.document, &path).map_err(|error| error.to_string())
        };
        match result {
            Ok(()) => state.set_status("Nivel exportado.", COLOR_SUCCESS),
            Err(error) => state.set_status(error, COLOR_ERROR),
        }
    }
}
fn export_zip(state: &mut AppState) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    state.capture_audio_settings();
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Paquete Unity", &["zip"])
        .set_file_name("song.zip")
        .save_file()
    else {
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
        if source.is_file() {
            media.push(PackageMedia {
                source_path: source,
                archive_name: cover.clone(),
            });
        }
    }
    match export_package_zip(&state.document, &media, &path) {
        Ok(()) => state.set_status(
            "Paquete ZIP exportado con niveles, configuración, audio e imagen de fondo.",
            COLOR_SUCCESS,
        ),
        Err(error) => state.set_status(error.to_string(), COLOR_ERROR),
    }
}

pub fn load_demo(state: &mut AppState, showcase: bool) {
    if let Err(error) = preserve_current(state) {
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
    start_untitled(state, doc);
}

pub fn render_transport(ui: &mut Ui, state: &mut AppState) {
    ui.menu_button("⚙", |ui| {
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
    });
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
        let is_level = path.is_dir()
            || path.extension().is_some_and(|e| {
                ["beatproj", "beat", "chart"]
                    .iter()
                    .any(|level| e.eq_ignore_ascii_case(level))
            });
        if is_level {
            request_action(state, ProjectAction::Open(path));
        } else if state.studio.browser.open {
            state.set_status(
                "Abre un proyecto antes de añadir audio, imágenes o fuentes.",
                COLOR_WARNING,
            );
        } else if is_audio(&path) {
            load_audio(state, &path, editor_audio::player::stem_id_from_path(&path));
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            match ext_lower.as_str() {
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
    if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
    }
    if state.studio.browser.open {
        return;
    }
    if let Some(shift) =
        ctx.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::S)).then_some(i.modifiers.shift))
    {
        save_project(state, shift);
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
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(450.0)
                    .show(ui, |ui| {
                        for (keys, description) in [
                            ("Espacio / W", "Reproducir, pausar / detener"),
                            ("Ctrl+S", "Guardar proyecto (también se guarda solo)"),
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
}

/// Questions about whole projects, shown over both the editor and the browser.
pub fn render_project_prompts(ctx: &Context, state: &mut AppState) {
    if let Some(action) = state.studio.pending_action.clone() {
        let name = state
            .studio
            .project_path
            .as_ref()
            .and_then(|path| path.file_name())
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut save = false;
        let mut discard = false;
        let mut cancel = false;
        egui::Window::new("Cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("«{name}» tiene cambios sin guardar."));
                ui.horizontal(|ui| {
                    save = ui.button("Guardar y continuar").clicked();
                    discard = ui.button("No guardar").clicked();
                    cancel = ui.button("Cancelar").clicked();
                });
            });
        if save {
            save_project(state, false);
        }
        if save || discard || cancel {
            state.studio.pending_action = None;
        }
        if discard {
            discard_changes(state);
        }
        // A failed save keeps the project open with its error in the status bar.
        if discard || save && is_saved(state) {
            perform_action(state, action);
        }
    }
    if state.studio.recovery_available {
        let mut restore = false;
        let mut dismiss = false;
        egui::Window::new("Recuperación del editor").collapsible(false).resizable(false).show(ctx,|ui|{
            ui.label("Hay una copia local de recuperación. Puedes abrirla o continuar con el nivel actual.");
            ui.horizontal(|ui|{restore=ui.button("Recuperar proyecto").clicked();dismiss=ui.button("Continuar con el actual").clicked();});
        });
        if restore {
            restore_recovery(state, &recovery_path());
            state.studio.recovery_available = false;
        }
        if dismiss {
            if let Err(error) = state.studio.library.dismiss_recovery(&recovery_path()) {
                log::warn!("No se pudo recordar la recuperación descartada: {error}");
            }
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
        .show(ctx, |ui| {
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
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Audio", &["mp3", "ogg", "wav", "flac", "m4a"])
            .pick_file()
        {
            load_audio(state, &path, &id);
        }
    }
    if batch {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Audio", &["mp3", "ogg", "wav", "flac", "m4a"])
            .pick_files()
        {
            for path in paths {
                let id = editor_audio::player::stem_id_from_path(&path);
                load_audio(state, &path, id);
            }
        }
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
    egui::Window::new("Ajustes y Metadatos de la Canción").open(&mut open).default_width(530.0).resizable(true).show(ctx,|ui|{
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
        write_atomic(&document, &path).unwrap();
        document.title = "Segunda versión".into();
        document.increment_revision();
        write_atomic(&document, &path).unwrap();
        let restored = load_project_file(&path).unwrap();
        assert_eq!(restored.title, "Segunda versión");
        assert_eq!(restored.revision, document.revision);
        assert!(!path.with_extension("beatproj.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
