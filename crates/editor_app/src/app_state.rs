use crate::live_sync::LiveSyncManager;
#[cfg(not(target_arch = "wasm32"))]
use editor_audio::decoder::decode_audio_file;
use editor_audio::decoder::WaveformData;
use editor_audio::player::AudioPlayer;
use editor_core::commands::{Command, HistoryManager};
use editor_core::document::{AudioStemSettings, BpmChange, ProjectDocument};
use editor_core::validation::{validate_document, ValidationDiagnostic};
use editor_timing::converter::TimingEngine;
use editor_timing::snap::SnapDivision;
use egui::Color32;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use editor_platform::{fs, time::Instant};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTab {
    Notas,
    UiEditor,
    Efectos,
    Lyrics,
    Previsualizacion,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
impl EditorTab {
    pub const ALL: [Self; 5] = [
        Self::Notas,
        Self::UiEditor,
        Self::Efectos,
        Self::Lyrics,
        Self::Previsualizacion,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectTrackKind {
    Fondo,
    Ambiente,
    Elementos,
    Color,
    Secciones,
    Custom,
}

#[derive(Clone, Debug)]
pub struct CustomEffectTrack {
    pub id: Uuid,
    #[allow(dead_code)]
    pub name: String,
    pub kind: EffectTrackKind,
}

impl EditorTab {
    pub fn name(&self) -> &'static str {
        match self {
            EditorTab::Notas => "Notas",
            EditorTab::UiEditor => "Interfaz UI",
            EditorTab::Efectos => "Efectos",
            EditorTab::Lyrics => "Lyrics",
            EditorTab::Previsualizacion => "Previsualización",
        }
    }
}

/// The melody audit as worker input.
#[cfg(target_arch = "wasm32")]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct MelodyWork {
    path: PathBuf,
    notes: Vec<editor_audio::NoteAuditInput>,
    resolution: u32,
    offset: f32,
    bpm_changes: Vec<BpmChange>,
}

#[cfg(target_arch = "wasm32")]
impl crate::work::Work for MelodyWork {
    const NAME: &'static str = "melody";
    type Output = editor_audio::MelodyAuditReport;

    fn files(&self) -> Vec<PathBuf> {
        vec![self.path.clone()]
    }

    fn run(self) -> Result<Self::Output, String> {
        let audio = editor_audio::decode_audio_file(&self.path).map_err(|e| e.to_string())?;
        let timing = TimingEngine::new(self.resolution, self.offset, &self.bpm_changes);
        Ok(editor_audio::audit_melody_vs_notes(
            &audio.mono_samples,
            audio.sample_rate,
            &self.notes,
            |tick| timing.tick_to_seconds(tick),
            |seconds| timing.seconds_to_tick(seconds),
        ))
    }
}

pub struct AppState {
    pub document: ProjectDocument,
    pub timing: TimingEngine,
    pub audio: AudioPlayer,
    pub waveform: Option<WaveformData>,
    waveform_stem: Option<String>,
    pub loaded_audio_path: Option<PathBuf>,
    pub history: HistoryManager,
    pub active_tab: EditorTab,

    // Selection
    pub selected_notes: HashSet<Uuid>,
    pub selected_events: HashSet<Uuid>,
    pub selected_lyrics_line: Option<usize>,
    pub selected_lyrics_word: Option<usize>,

    // Effect Tracks (CapCut Timeline)
    pub effect_tracks: Vec<CustomEffectTrack>,
    pub event_track_assignments: HashMap<Uuid, Uuid>,
    pub active_effect_track_id: Option<Uuid>,

    // UI HUD Layout Editor
    pub ui_layout: crate::tabs::tab_ui::UiLayoutState,

    // Navigation & editing controls
    pub snap: SnapDivision,
    pub pixels_per_second: f32,
    #[allow(dead_code)]
    pub scroll_offset_seconds: f32,

    // Preview
    pub preview_1_to_1: bool,
    pub preview_autoplay: bool,
    pub preview_note_speed: f32,
    pub practice_lane_press: [bool; 5],

    // Modals & messages
    pub show_validation_modal: bool,
    pub show_melody_audit_modal: bool,
    pub melody_audit_report: Option<editor_audio::MelodyAuditReport>,
    pub melody_audit_filter: Option<editor_audio::MelodyIssueKind>,
    pub audio_mono_samples: Option<std::sync::Arc<Vec<f32>>>,
    pub audio_sample_rate: u32,
    pub show_export_modal: bool,
    pub show_metadata_modal: bool,
    pub validation_diagnostics: Vec<ValidationDiagnostic>,
    pub status_message: Option<(String, Instant, Color32)>,
    pub export_dest_path: String,
    #[cfg(target_arch = "wasm32")]
    melody_work: Option<crate::work::Running<MelodyWork>>,
    pub live_sync: LiveSyncManager,
    pub studio: crate::studio::StudioState,
}

impl AppState {
    pub fn new() -> Self {
        let doc = ProjectDocument::default();
        let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
        let audio = AudioPlayer::new();
        let history = HistoryManager::new();

        Self {
            document: doc,
            timing,
            audio,
            waveform: None,
            waveform_stem: None,
            loaded_audio_path: None,
            history,
            active_tab: EditorTab::Notas,
            selected_notes: HashSet::new(),
            selected_events: HashSet::new(),
            selected_lyrics_line: None,
            selected_lyrics_word: None,
            effect_tracks: Vec::new(),
            event_track_assignments: HashMap::new(),
            active_effect_track_id: None,
            ui_layout: crate::tabs::tab_ui::UiLayoutState::default(),
            snap: SnapDivision::Quarter,
            pixels_per_second: 120.0,
            scroll_offset_seconds: 0.0,
            preview_1_to_1: false,
            preview_autoplay: true,
            preview_note_speed: 3.0,
            practice_lane_press: [false; 5],
            show_validation_modal: false,
            show_melody_audit_modal: false,
            melody_audit_report: None,
            melody_audit_filter: None,
            audio_mono_samples: None,
            audio_sample_rate: 44100,
            show_export_modal: false,
            show_metadata_modal: false,
            validation_diagnostics: Vec::new(),
            status_message: Some((
                "Listo. Abre una canción existente o comienza un nuevo nivel.".to_string(),
                Instant::now(),
                Color32::from_rgb(0x55, 0xD6, 0xBE),
            )),
            export_dest_path: String::new(),
            #[cfg(target_arch = "wasm32")]
            melody_work: None,
            live_sync: LiveSyncManager::new(),
            studio: crate::studio::StudioState::new(),
        }
    }

    pub fn set_status(&mut self, text: impl Into<String>, color: Color32) {
        self.status_message = Some((text.into(), Instant::now(), color));
    }

    pub fn refresh_timing(&mut self) {
        self.timing = TimingEngine::new(
            self.document.resolution,
            self.document.offset,
            &self.document.bpm_changes,
        );
    }

    /// Change the tempo from this tick onward, preserving other tempo changes.
    /// Store a complete tempo map so undo and redo restore the same timing.
    pub fn set_bpm_at_tick(&mut self, tick: i64, bpm: f32) -> bool {
        if !bpm.is_finite() || bpm < 0.1 {
            self.set_status(
                "El BPM debe ser un número de al menos 0.1.",
                Color32::from_rgb(0xF5, 0xA6, 0x23),
            );
            return false;
        }

        let tick = tick.max(0);
        let old_bpms = self.document.bpm_changes.clone();
        let mut new_bpms = old_bpms.clone();
        // Replace all entries at this tick so an imported duplicate cannot
        // silently override the tempo just entered by the user.
        new_bpms.retain(|change| change.tick != tick);
        new_bpms.push(BpmChange { tick, bpm });
        new_bpms.sort_by_key(|change| change.tick);

        if new_bpms == old_bpms {
            return false;
        }

        self.history.execute(
            Command::SetBpmChanges { old_bpms, new_bpms },
            &mut self.document,
        );
        self.refresh_timing();
        let message = if tick == 0 {
            format!("BPM inicial actualizado a {bpm:.1}.")
        } else {
            format!("BPM actualizado a {bpm:.1} desde el tick {tick}.")
        };
        self.set_status(message, Color32::from_rgb(0x55, 0xD6, 0xBE));
        true
    }

    pub fn undo(&mut self) -> bool {
        crate::tabs::tab_ui::finish_pending_edit(self);
        let changed = self.history.undo(&mut self.document);
        if changed {
            self.refresh_timing();
            self.retain_valid_selection();
        }
        changed
    }

    pub fn redo(&mut self) -> bool {
        crate::tabs::tab_ui::finish_pending_edit(self);
        let changed = self.history.redo(&mut self.document);
        if changed {
            self.refresh_timing();
            self.retain_valid_selection();
        }
        changed
    }

    pub fn load_document(&mut self, new_doc: ProjectDocument) {
        self.ui_layout = crate::tabs::tab_ui::UiLayoutState::default();
        self.audio.clear_stems();
        self.waveform = None;
        self.waveform_stem = None;
        self.loaded_audio_path = None;
        self.audio_mono_samples = None;
        self.audio_sample_rate = 0;
        self.effect_tracks.clear();
        self.event_track_assignments.clear();
        self.active_effect_track_id = None;
        self.practice_lane_press = [false; 5];
        self.document = new_doc;
        self.refresh_timing();
        self.history.clear();
        self.selected_notes.clear();
        self.selected_events.clear();
        self.selected_lyrics_line = None;
        self.selected_lyrics_word = None;
        self.show_validation_modal = false;
        self.validation_diagnostics.clear();
        self.show_melody_audit_modal = false;
        self.melody_audit_report = None;
        self.melody_audit_filter = None;
        self.show_export_modal = false;
        self.export_dest_path.clear();
        self.show_metadata_modal = false;
        self.studio.reset_for_document();

        // Try to load audio from source folder
        if let Some(ref folder) = self.document.source_folder {
            let audio_path = folder.join(&self.document.audio_file);
            if fs::exists(&audio_path) {
                self.load_audio_file(&audio_path);
            }
        }

        let saved_stems = self.document.audio_stems.clone();
        for saved in saved_stems {
            let path = if editor_platform::is_absolute(&saved.path) {
                saved.path.clone()
            } else {
                self.document
                    .source_folder
                    .as_ref()
                    .map(|f| f.join(&saved.path))
                    .unwrap_or(saved.path.clone())
            };
            if fs::is_file(&path) {
                if saved.id == "song" && self.loaded_audio_path.as_ref() != Some(&path) {
                    self.load_audio_file(&path);
                } else if saved.id != "song" {
                    let _ = self.audio.load_stem(&saved.id, &path, 0.0);
                }
                if let Some(stem) = self.audio.stems.iter_mut().find(|s| s.id == saved.id) {
                    stem.volume = saved.volume;
                    stem.muted = saved.muted;
                    stem.solo = saved.solo;
                }
            }
        }
        self.audio.refresh_mix();
        self.refresh_waveform();

        let font_issue = self
            .document
            .font_path()
            .and_then(|path| editor_core::fonts::validate_font_file(&path).err());
        if let Some(error) = font_issue {
            self.set_status(
                format!("Nivel cargado. {error}. Revisa la fuente en Metadatos Canción."),
                Color32::from_rgb(0xF5, 0xA6, 0x23),
            );
        } else if let Some(path) = self
            .document
            .background_path()
            .filter(|path| !fs::is_file(&path))
        {
            self.set_status(
                format!("Nivel cargado. No se encuentra la imagen de fondo: {}. Puedes elegir otra imagen en Ajustes.", path.display()),
                Color32::from_rgb(0xF5, 0xA6, 0x23),
            );
        } else if self.waveform_stem.is_none()
            && !self.document.audio_file.is_empty()
            && self.loaded_audio_path.is_none()
        {
            self.set_status(
                format!(
                    "Nivel cargado. No se pudo cargar el audio '{}'. Revisa la ruta en Metadatos.",
                    self.document.audio_file
                ),
                Color32::from_rgb(0xF5, 0xA6, 0x23),
            );
        } else {
            self.set_status(
                format!("Canción '{}' cargada correctamente.", self.document.title),
                Color32::from_rgb(0x55, 0xD6, 0xBE),
            );
        }
    }

    fn retain_valid_selection(&mut self) {
        let notes: HashSet<_> = self
            .document
            .active_track()
            .map(|track| track.notes.iter().map(|note| note.id).collect())
            .unwrap_or_default();
        self.selected_notes.retain(|id| notes.contains(id));
        let events: HashSet<_> = self.document.events.iter().map(|event| event.id).collect();
        self.selected_events.retain(|id| events.contains(id));
    }

    pub fn load_audio_file(&mut self, path: &Path) {
        self.set_status(
            format!("Decodificando audio: {}...", path.display()),
            Color32::from_rgb(0xF5, 0xA6, 0x23),
        );

        #[cfg(target_arch = "wasm32")]
        {
            // The worker that prepares playback also returns the waveform.
            self.audio.load_file(path, 0.0);
            let loaded = self.audio.stems.iter().any(|stem| {
                stem.id == "song" && stem.path.as_deref() == Some(path)
            });
            if loaded {
                self.waveform = None;
                self.waveform_stem = Some("song".into());
                self.loaded_audio_path = Some(path.to_path_buf());
                self.set_status(
                    "Preparando el audio… Puedes seguir editando.",
                    Color32::from_rgb(0xF5, 0xA6, 0x23),
                );
            } else {
                let error = self.audio.last_error.take().unwrap_or_default();
                self.set_status(
                    format!("No se pudo leer el audio: {error}"),
                    Color32::from_rgb(0xE0, 0x56, 0x56),
                );
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        match decode_audio_file(path) {
            Ok(decoded) => {
                let dur = decoded.duration_seconds;
                self.waveform = Some(decoded.waveform);
                self.waveform_stem = Some("song".into());
                self.audio_sample_rate = decoded.sample_rate;
                self.audio_mono_samples = Some(std::sync::Arc::new(decoded.mono_samples));
                self.audio.load_file(path, dur);
                self.loaded_audio_path = Some(path.to_path_buf());
                self.set_status(
                    format!("Audio cargado ({:.1}s, {} Hz)", dur, decoded.sample_rate),
                    Color32::from_rgb(0x50, 0xC8, 0x78),
                );
            }
            Err(e) => {
                self.set_status(
                    format!("Aviso al cargar audio: {e}. Se usará reloj de simulación."),
                    Color32::from_rgb(0xF5, 0xA6, 0x23),
                );
            }
        }
    }

    pub fn load_audio_stem(&mut self, id: &str, path: &Path) -> Result<(), String> {
        self.audio.load_stem(id, path, 0.0)?;
        if self.waveform_stem.as_deref() == Some(id) {
            self.waveform = None;
        }
        self.refresh_waveform();
        Ok(())
    }

    pub fn remove_audio_stem(&mut self, id: &str) {
        self.audio.remove_stem(id);
        if id == "song" {
            self.loaded_audio_path = None;
            self.audio_mono_samples = None;
            self.audio_sample_rate = 0;
        }
        self.refresh_waveform();
    }

    /// Picks up what the worker finished since the last frame.
    #[cfg(target_arch = "wasm32")]
    pub fn poll_background(&mut self) {
        if self.waveform.is_none() {
            let ready = self.audio.stems.iter().find(|stem| {
                self.waveform_stem.as_deref() == Some(stem.id.as_str())
            });
            if let Some(waveform) = ready.and_then(|stem| stem.waveform.clone()) {
                self.waveform = Some((*waveform).clone());
                self.set_status(
                    format!("Audio listo ({:.1} s).", self.audio.duration_seconds),
                    Color32::from_rgb(0x50, 0xC8, 0x78),
                );
            }
        }
        if let Some(error) = editor_platform::web::take_storage_error() {
            self.set_status(error, Color32::from_rgb(0xE0, 0x56, 0x56));
        }
        if let Some(result) = self.melody_work.as_ref().and_then(|work| work.poll()) {
            self.melody_work = None;
            match result {
                Ok(report) => self.show_melody_report(report),
                Err(error) => self.set_status(error, Color32::from_rgb(0xE0, 0x56, 0x56)),
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn select_waveform_stem(&mut self, id: &str) -> Result<(), String> {
        let stem = self
            .audio
            .stems
            .iter()
            .find(|stem| stem.id == id && stem.path.is_some())
            .ok_or("La pista no tiene audio cargado.")?;
        self.waveform = stem.waveform.as_ref().map(|waveform| (**waveform).clone());
        self.waveform_stem = Some(id.into());
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn select_waveform_stem(&mut self, id: &str) -> Result<(), String> {
        let path = self
            .audio
            .stems
            .iter()
            .find(|stem| stem.id == id)
            .and_then(|stem| stem.path.as_deref())
            .ok_or("La pista no tiene audio cargado.")?;
        let decoded = decode_audio_file(path).map_err(|error| error.to_string())?;
        self.audio
            .set_decoded_stem_duration(id, decoded.duration_seconds);
        self.waveform = Some(decoded.waveform);
        self.waveform_stem = Some(id.into());
        Ok(())
    }

    pub(crate) fn waveform_stem_id(&self) -> Option<&str> {
        self.waveform_stem.as_deref()
    }

    pub fn refresh_waveform(&mut self) {
        if self.waveform.is_some()
            && self.audio.stems.iter().any(|stem| {
                self.waveform_stem.as_deref() == Some(stem.id.as_str()) && stem.path.is_some()
            })
        {
            return;
        }
        let previous = self.waveform_stem.take();
        self.waveform = None;
        let mut candidates: Vec<_> = self
            .audio
            .stems
            .iter()
            .filter(|stem| stem.path.is_some())
            .map(|stem| stem.id.clone())
            .collect();
        candidates.sort_by_key(|id| Some(id) != previous.as_ref());
        for id in candidates {
            if self.select_waveform_stem(&id).is_ok() {
                break;
            }
        }
    }

    pub fn preview_audio_path(&self) -> Option<&Path> {
        self.loaded_audio_path.as_deref().or_else(|| {
            self.audio.stems.iter()
                .find(|stem| self.waveform_stem.as_deref() == Some(stem.id.as_str()))
                .and_then(|stem| stem.path.as_deref())
        })
    }

    pub fn has_open_modal(&self) -> bool {
        self.show_validation_modal
            || self.show_melody_audit_modal
            || self.show_export_modal
            || self.show_metadata_modal
            || self.studio.has_open_modal()
    }

    pub fn run_validation(&mut self) {
        crate::tabs::tab_ui::finish_pending_edit(self);
        self.validation_diagnostics = validate_document(&self.document);
        self.show_validation_modal = true;
    }

    #[cfg(target_arch = "wasm32")]
    pub fn run_melody_audit(&mut self) {
        let Some(path) = self.loaded_audio_path.clone() else {
            self.set_status(
                "Carga un archivo de audio para auditar la coherencia melódica.",
                Color32::from_rgb(0xF5, 0xA6, 0x23),
            );
            return;
        };
        let work = MelodyWork {
            path,
            notes: self.melody_notes(),
            resolution: self.document.resolution,
            offset: self.document.offset,
            bpm_changes: self.document.bpm_changes.clone(),
        };
        match crate::work::Running::start(&egui::Context::default(), work) {
            Ok(work) => {
                self.melody_work = Some(work);
                self.set_status(
                    "Comparando las notas con el audio…",
                    Color32::from_rgb(0xF5, 0xA6, 0x23),
                );
            }
            Err(error) => self.set_status(error, Color32::from_rgb(0xE0, 0x56, 0x56)),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn run_melody_audit(&mut self) {
        let (samples, sample_rate) = match (&self.audio_mono_samples, self.audio_sample_rate) {
            (Some(s), sr) if sr > 0 => (s.clone(), sr),
            _ => {
                if let Some(path) = &self.loaded_audio_path {
                    match decode_audio_file(path) {
                        Ok(decoded) => {
                            let sr = decoded.sample_rate;
                            let s = std::sync::Arc::new(decoded.mono_samples);
                            self.audio_mono_samples = Some(s.clone());
                            self.audio_sample_rate = sr;
                            (s, sr)
                        }
                        Err(e) => {
                            self.set_status(
                                format!("Error al leer audio para auditoría: {e}"),
                                Color32::from_rgb(0xF5, 0xA6, 0x23),
                            );
                            return;
                        }
                    }
                } else {
                    self.set_status(
                        "Carga un archivo de audio para auditar la coherencia melódica."
                            .to_string(),
                        Color32::from_rgb(0xF5, 0xA6, 0x23),
                    );
                    return;
                }
            }
        };

        let timing = &self.timing;
        let report = editor_audio::audit_melody_vs_notes(
            &samples,
            sample_rate,
            &self.melody_notes(),
            |t| timing.tick_to_seconds(t),
            |s| timing.seconds_to_tick(s),
        );
        self.show_melody_report(report);
    }

    fn melody_notes(&self) -> Vec<editor_audio::NoteAuditInput> {
        let mut notes: Vec<_> = self
            .document
            .active_track()
            .into_iter()
            .flat_map(|track| &track.notes)
            .map(|note| editor_audio::NoteAuditInput {
                tick: note.tick,
                lane: note.lane as usize,
                length: note.length,
            })
            .collect();
        notes.sort_by_key(|note| note.tick);
        notes
    }

    fn show_melody_report(&mut self, report: editor_audio::MelodyAuditReport) {
        let issues_count = report.items.len();
        let score = report.musical_coherence_percent;
        self.melody_audit_report = Some(report);
        self.show_melody_audit_modal = true;
        self.set_status(
            format!("Auditoría melódica: {score:.0}% coherencia ({issues_count} sugerencias)."),
            Color32::from_rgb(0x50, 0xC8, 0x78),
        );
    }

    pub fn capture_audio_settings(&mut self) {
        let settings: Vec<_> = self
            .audio
            .stems
            .iter()
            .filter_map(|s| {
                s.path.as_ref().map(|path| AudioStemSettings {
                    id: s.id.clone(),
                    path: path.clone(),
                    volume: s.volume,
                    muted: s.muted,
                    solo: s.solo,
                })
            })
            .collect();
        if settings != self.document.audio_stems {
            self.document.audio_stems = settings;
            self.document.increment_revision();
        }
    }

    pub fn add_effect_track(&mut self, kind: EffectTrackKind) -> Uuid {
        let count = self.effect_tracks.iter().filter(|t| t.kind == kind).count() + 1;
        let name = match kind {
            EffectTrackKind::Fondo => format!("🎬 Fondo {}", count),
            EffectTrackKind::Ambiente => format!("🌑 Pantalla {}", count),
            EffectTrackKind::Elementos => format!("⚡ Elementos {}", count),
            EffectTrackKind::Color => format!("🎨 Luces {}", count),
            EffectTrackKind::Secciones => format!("🔖 Secciones {}", count),
            EffectTrackKind::Custom => format!("⚙️ FX {}", count),
        };
        let track = CustomEffectTrack {
            id: Uuid::new_v4(),
            name,
            kind,
        };
        let id = track.id;
        self.effect_tracks.push(track);
        self.active_effect_track_id = Some(id);
        id
    }

    pub fn ensure_effect_track_for(&mut self, kind: EffectTrackKind) -> Uuid {
        if let Some(active_id) = self.active_effect_track_id {
            if self
                .effect_tracks
                .iter()
                .any(|t| t.id == active_id && t.kind == kind)
            {
                return active_id;
            }
        }
        if let Some(track) = self.effect_tracks.iter().find(|t| t.kind == kind) {
            return track.id;
        }
        self.add_effect_track(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_seconds(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
    }

    #[test]
    fn tempo_edits_and_history_rebuild_the_timing_engine() {
        let mut state = AppState::new();
        let beat = state.document.resolution as i64;
        assert_seconds(state.timing.tick_to_seconds(beat), 0.5);

        assert!(state.set_bpm_at_tick(0, 150.0));
        assert_seconds(state.timing.tick_to_seconds(beat), 0.4);
        assert_eq!(state.timing.seconds_to_tick(0.4), beat);
        assert!(state.undo());
        assert_seconds(state.timing.tick_to_seconds(beat), 0.5);
        assert!(state.redo());
        assert_seconds(state.timing.tick_to_seconds(beat), 0.4);
    }

    #[test]
    fn local_tempo_edits_preserve_other_changes_and_replace_the_same_tick() {
        let mut state = AppState::new();
        let beat = state.document.resolution as i64;
        state.document.bpm_changes.push(BpmChange {
            tick: beat * 4,
            bpm: 60.0,
        });
        state.refresh_timing();

        assert!(state.set_bpm_at_tick(beat * 2, 180.0));
        assert_eq!(
            state.document.bpm_changes,
            vec![
                BpmChange {
                    tick: 0,
                    bpm: 120.0
                },
                BpmChange {
                    tick: beat * 2,
                    bpm: 180.0
                },
                BpmChange {
                    tick: beat * 4,
                    bpm: 60.0
                },
            ]
        );
        assert_seconds(state.timing.tick_to_seconds(beat * 2), 1.0);
        assert_seconds(state.timing.tick_to_seconds(beat * 4), 1.0 + 2.0 / 3.0);
        assert_seconds(state.timing.tick_to_seconds(beat * 5), 2.0 + 2.0 / 3.0);

        assert!(state.set_bpm_at_tick(beat * 2, 240.0));
        assert_eq!(state.document.bpm_changes.len(), 3);
        assert_seconds(state.timing.tick_to_seconds(beat * 4), 1.5);
        assert_seconds(state.timing.tick_to_seconds(beat * 5), 2.5);
        assert!(state.undo());
        assert_seconds(state.timing.tick_to_seconds(beat * 4), 1.0 + 2.0 / 3.0);
    }

    #[test]
    fn invalid_and_unchanged_tempos_do_not_create_history() {
        let mut state = AppState::new();
        let original_revision = state.document.revision;
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0, 0.09] {
            assert!(!state.set_bpm_at_tick(0, invalid));
        }
        assert!(!state.set_bpm_at_tick(0, 120.0));
        assert!(!state.history.can_undo());
        assert_eq!(state.document.revision, original_revision);
        assert_eq!(state.timing.bpm_at_tick(0), 120.0);

        assert!(state.set_bpm_at_tick(-192, 90.0));
        assert_eq!(
            state.document.bpm_changes,
            vec![BpmChange { tick: 0, bpm: 90.0 }]
        );
        assert!(state.undo());
        assert!(!state.undo());
        assert_eq!(state.timing.bpm_at_tick(0), 120.0);
    }

    #[test]
    fn test_melody_audit_generates_report_and_opens_modal() {
        let mut state = AppState::new();
        let sample_rate = 44100;
        let mut samples = vec![0.0_f32; sample_rate as usize * 2];
        for (i, sample) in samples.iter_mut().enumerate() {
            let t = i as f32 / sample_rate as f32;
            *sample = (2.0 * std::f32::consts::PI * 440.0 * t).sin();
        }
        state.audio_sample_rate = sample_rate;
        state.audio_mono_samples = Some(std::sync::Arc::new(samples));

        state.document.tracks[0]
            .notes
            .push(editor_core::document::Note::new_tap(0, 0));

        state.run_melody_audit();
        assert!(state.show_melody_audit_modal);
        assert!(state.melody_audit_report.is_some());
        let report = state.melody_audit_report.unwrap();
        assert_eq!(report.total_notes_evaluated, 1);
    }
}
