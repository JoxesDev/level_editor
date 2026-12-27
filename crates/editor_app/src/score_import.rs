use crate::compact::FitScreen;
use crate::{
    app_state::{AppState, EditorTab},
    file_dialog,
    score_chart::{self, ComparisonMode, Draft, ImportOptions, Instrument, ProjectTiming},
    theme::{COLOR_ERROR, COLOR_SUCCESS, COLOR_TEXT_MUTED},
    work::{Running, Work},
};
use editor_core::{commands::Command, document::Track};
use editor_formats::musicxml::{DrumSound, MusicXmlFile, ScoreContent, ScorePart};
use egui::{Context, Ui};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

const SCORE_FILE: &str = "score_file";
const SCORE_STEM: &str = "score_stem";

/// Everything [`score_chart::analyze`] needs, so it can run elsewhere.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ScoreWork {
    score: PathBuf,
    /// Already read here; a worker opens it again.
    #[serde(skip)]
    file: Option<Arc<MusicXmlFile>>,
    part: usize,
    content: ScoreContent,
    stem: PathBuf,
    timing: ProjectTiming,
    options: ImportOptions,
}

impl Work for ScoreWork {
    const NAME: &'static str = "score";
    type Output = Draft;

    fn files(&self) -> Vec<PathBuf> {
        vec![self.score.clone(), self.stem.clone()]
    }

    fn run(self) -> Result<Draft, String> {
        let file = match self.file {
            Some(file) => file,
            None => Arc::new(MusicXmlFile::open(&self.score)?),
        };
        score_chart::analyze(
            &file,
            self.part,
            &self.content,
            &self.stem,
            self.timing,
            self.options,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProjectVersion {
    id: Uuid,
    revision: u64,
}

impl ProjectVersion {
    fn current(state: &AppState) -> Self {
        Self {
            id: state.document.id,
            revision: state.document.revision,
        }
    }
}

struct Pending {
    version: ProjectVersion,
    running: Running<ScoreWork>,
}

struct Reviewed {
    version: ProjectVersion,
    draft: Draft,
}

struct LoadedScore {
    path: PathBuf,
    file: Arc<MusicXmlFile>,
}

#[derive(Default)]
pub struct ScoreImportUi {
    pub(crate) open: bool,
    instrument: Instrument,
    score: Option<LoadedScore>,
    part: Option<usize>,
    content: ScoreContent,
    drum_sounds: BTreeSet<DrumSound>,
    stem: Option<PathBuf>,
    offset_ms: i32,
    use_score_timing: bool,
    comparison: ComparisonMode,
    pending: Option<Pending>,
    reviewed: Option<Reviewed>,
    error: Option<String>,
    replace: bool,
    agent_project: Option<Uuid>,
    manual_timing: bool,
    timing_reviewed: bool,
}

impl ScoreImportUi {
    fn selected_part(&self) -> Option<&ScorePart> {
        self.score.as_ref()?.file.parts.get(self.part?)
    }

    fn is_ready(&self) -> bool {
        let Some(part) = self.selected_part() else {
            return false;
        };
        self.stem.is_some()
            && !part.voices.is_empty()
            && (self.instrument != Instrument::Drums
                || !part
                    .drum_sounds(&self.content)
                    .is_disjoint(&self.drum_sounds))
    }

    fn choose_score(&mut self, path: PathBuf) {
        reset_analysis(self);
        self.score = None;
        self.part = None;
        self.content = ScoreContent::All;
        self.drum_sounds = BTreeSet::from([DrumSound::Kick, DrumSound::Snare]);
        match MusicXmlFile::open(&path) {
            Ok(file) => {
                self.part = file.suggested_part(self.instrument.part_names());
                self.score = Some(LoadedScore {
                    path,
                    file: Arc::new(file),
                });
            }
            Err(error) => self.error = Some(error),
        }
    }
}

pub fn agent_generation(
    ctx: &Context,
    state: &mut AppState,
    tool: &str,
    args: Value,
) -> crate::agent_wire::Reply {
    if args.as_object().is_none_or(|args| !args.is_empty()) {
        return Err(
            "Usa los archivos elegidos en el editor. Esta herramienta no recibe argumentos.".into(),
        );
    }
    let mut modal = std::mem::take(&mut state.studio.score_import);
    let result = (|| {
        if modal.agent_project != Some(state.document.id) || !modal.is_ready() {
            return Err("Abre Configurar generación en el panel MCP, elige la parte del MusicXML y el stem, y pulsa Habilitar generación para el agente.".into());
        }
        let version = ProjectVersion::current(state);
        let stale_draft = modal
            .reviewed
            .as_ref()
            .is_some_and(|draft| draft.version != version);
        if tool == "generar_pista" {
            if modal.pending.is_none() && (modal.reviewed.is_none() || stale_draft) {
                start_analysis(&mut modal, state, ctx.clone());
            }
            modal.open = true;
        }
        let track = modal.instrument.track_name();
        if modal.pending.is_some() {
            return Ok(json!({"estado": "analizando", "pista": track}));
        }
        if let Some(error) = &modal.error {
            return Err(error.clone());
        }
        if stale_draft && tool == "estado_generacion" {
            return Err("El proyecto cambió durante el análisis. Genera la pista de nuevo.".into());
        }
        if let Some(reviewed) = &modal.reviewed {
            let draft = &reviewed.draft;
            return Ok(json!({
                "estado": if draft.notes.is_empty() { "sin notas jugables" } else { "pendiente de revisión" },
                "pista": track,
                "notas": draft.notes.len(),
                "ataques": draft.notes.chunk_by(|a, b| a.tick == b.tick).count(),
                "ataques_partitura": draft.score_attacks,
                "descartadas_por_silencio": draft.silence,
                "audio_despues_de_la_partitura": draft.audio_after_score,
                "sincronizacion_ajustada": draft.sync.adjusted,
                "sincronizacion_necesita_revision": draft.sync.needs_review,
                "sincronizacion": draft.sync.message,
                "desajuste_original": draft.sync.original_error,
                "desajuste_estimado": draft.sync.fitted_error,
            }));
        }
        Ok(json!({"estado": "lista para generar", "pista": track}))
    })();
    state.studio.score_import = modal;
    result
}

pub fn open(state: &mut AppState) {
    let doc = &state.document;
    let new_level = doc
        .tracks
        .iter()
        .all(|track| track.notes.is_empty() && track.star_power_phrases.is_empty())
        && doc.events.iter().all(|event| event.tick == 0)
        && doc.lyrics.main.is_empty();
    let modal = &mut state.studio.score_import;
    if modal.pending.is_none() && modal.reviewed.is_none() && modal.agent_project.is_none() {
        modal.use_score_timing = new_level;
    }
    modal.open = true;
}

fn has_other_track_content(state: &AppState, instrument: Instrument) -> bool {
    let target = target_track(&state.document.tracks, instrument);
    state
        .document
        .tracks
        .iter()
        .enumerate()
        .any(|(index, track)| {
            Some(index) != target
                && (!track.notes.is_empty() || !track.star_power_phrases.is_empty())
        })
}

pub fn render(ctx: &Context, state: &mut AppState) {
    let mut modal = std::mem::take(&mut state.studio.score_import);
    if let Some(pending) = modal.pending.take() {
        match pending.running.poll() {
            Some(Ok(draft)) => {
                modal.reviewed = Some(Reviewed {
                    version: pending.version,
                    draft,
                })
            }
            Some(Err(error)) => modal.error = Some(error),
            None => modal.pending = Some(pending),
        }
    }
    let mut visible = modal.open;
    if visible {
        egui::Window::new("Importar partitura con audio")
            .open(&mut visible)
            .collapsible(false)
            .default_width(505.0)
            .fit(ctx).show(ctx, |ui| draw(ui, &mut modal, state));
        modal.open &= visible;
    }
    state.studio.score_import = modal;
}

fn draw(ui: &mut Ui, modal: &mut ScoreImportUi, state: &mut AppState) {
    let checking = modal.pending.is_some();
    ui.add_enabled_ui(!checking, |ui| {
        let previous = modal.instrument;
        egui::ComboBox::from_label("Instrumento de destino")
            .selected_text(modal.instrument.label())
            .show_ui(ui, |ui| {
                for instrument in Instrument::ALL {
                    ui.selectable_value(&mut modal.instrument, instrument, instrument.label());
                }
            });
        if previous != modal.instrument {
            modal.stem = None;
            if modal.part.is_none() {
                modal.part = modal
                    .score
                    .as_ref()
                    .and_then(|score| score.file.suggested_part(modal.instrument.part_names()));
            }
            reset_analysis(modal);
        }
        ui.horizontal(|ui| {
            if ui.button("Elegir MusicXML…").clicked() {
                file_dialog::open(SCORE_FILE, "MusicXML", &["musicxml", "xml", "mxl"]);
            }
            if let Some(path) = file_dialog::take(SCORE_FILE) {
                let detected = editor_audio::stem_id_from_path(&path);
                if let Some(instrument) = Instrument::ALL
                    .into_iter()
                    .find(|inst| inst.stem_id() == detected)
                {
                    if modal.instrument != instrument {
                        modal.instrument = instrument;
                        modal.stem = None;
                    }
                }
                modal.choose_score(path);
            }
            file_label(ui, modal.score.as_ref().map(|score| score.path.as_path()));
        });
        draw_score_selection(ui, modal);
        ui.horizontal(|ui| {
            if ui.button("Elegir stem…").clicked() {
                file_dialog::open(SCORE_STEM, "Audio", file_dialog::AUDIO);
            }
            if let Some(path) = file_dialog::take(SCORE_STEM) {
                modal.stem = Some(path);
                reset_analysis(modal);
            }
            let loaded = state
                .audio
                .stems
                .iter()
                .find(|stem| stem.id == modal.instrument.stem_id())
                .and_then(|stem| stem.path.as_deref());
            if ui
                .add_enabled(
                    loaded.is_some(),
                    egui::Button::new("Usar stem de Multipista"),
                )
                .clicked()
            {
                modal.stem = loaded.map(Path::to_owned);
                reset_analysis(modal);
            }
            file_label(ui, modal.stem.as_deref());
        });
        ui.horizontal(|ui| {
            ui.label("Desfase de la partitura sobre el audio");
            if ui
                .add(
                    egui::DragValue::new(&mut modal.offset_ms)
                        .range(-30_000..=30_000)
                        .speed(1.0)
                        .suffix(" ms"),
                )
                .changed()
            {
                reset_analysis(modal);
            }
        });
        let preserve_clock = has_other_track_content(state, modal.instrument);
        if preserve_clock { modal.use_score_timing = false; }
        if ui.add_enabled_ui(!preserve_clock, |ui| ui.checkbox(
                &mut modal.use_score_timing,
                "Aplicar el tempo, compás y desfase del análisis al proyecto",
            )).inner
            .changed()
        {
            reset_analysis(modal);
        }
        if ui.checkbox(&mut modal.manual_timing, "Usar únicamente los tiempos escritos (sin ajuste al stem)").changed() {
            reset_analysis(modal);
        }
        if !modal.manual_timing {
            ui.label(egui::RichText::new("Se contrastan las alturas o los golpes de batería con el stem aislado. La batería también se comprueba contra el reloj del proyecto.").color(COLOR_TEXT_MUTED));
        }
        if preserve_clock {
            ui.colored_label(COLOR_TEXT_MUTED, "Se conserva el reloj de las otras pistas. El análisis ajustará únicamente la pista importada.");
        }
        if modal.use_score_timing
            && state
                .document
                .tracks
                .iter()
                .any(|track| !track.notes.is_empty())
        {
            ui.colored_label(
                COLOR_TEXT_MUTED,
                "Este cambio de tempo también afecta las pistas existentes.",
            );
        }
        ui.horizontal(|ui| {
            ui.label("Comparación con el stem");
            let previous = modal.comparison;
            egui::ComboBox::from_id_salt("score_comparison_mode")
                .selected_text(modal.comparison.label())
                .show_ui(ui, |ui| {
                    for mode in ComparisonMode::ALL {
                        ui.selectable_value(&mut modal.comparison, mode, mode.label());
                    }
                });
            if previous != modal.comparison {
                reset_analysis(modal);
            }
        });
        ui.label(egui::RichText::new(modal.comparison.description()).color(COLOR_TEXT_MUTED));
        let enabled = modal.is_ready();
        if modal.agent_project == Some(state.document.id) {
            if ui
                .button("Deshabilitar generación para el agente")
                .clicked()
            {
                modal.agent_project = None;
            }
        } else if !crate::studio::WEB && ui
            .add_enabled(
                enabled,
                egui::Button::new("Habilitar generación para el agente"),
            )
            .clicked()
        {
            reset_analysis(modal);
            modal.agent_project = Some(state.document.id);
            modal.open = false;
        }
        if ui
            .add_enabled(enabled, egui::Button::new("Analizar partitura y stem"))
            .clicked()
        {
            start_analysis(modal, state, ui.ctx().clone());
        }
    });
    if checking {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Comparando notas con el stem…");
        });
    }
    if let Some(error) = &modal.error {
        ui.colored_label(COLOR_ERROR, error);
    }
    let Some(reviewed) = &modal.reviewed else {
        return;
    };
    let draft = &reviewed.draft;
    ui.separator();
    if draft.sync.checked {
        ui.colored_label(
            if draft.sync.needs_review {
                COLOR_ERROR
            } else {
                COLOR_TEXT_MUTED
            },
            &draft.sync.message,
        );
        if draft.sync.needs_review {
            ui.checkbox(
                &mut modal.timing_reviewed,
                "He comprobado la sincronización y quiero usar estos tiempos",
            );
        }
    }
    ui.strong(format!(
        "{} · {} notas jugables · {:.1} BPM en partitura",
        draft.part_name,
        draft.notes.len(),
        draft.score_bpm
    ));
    let chart_attacks = draft.notes.chunk_by(|a, b| a.tick == b.tick).count();
    ui.label(format!(
        "{chart_attacks} de {} ataques de la partitura · {} notas leídas",
        draft.score_attacks, draft.score_notes
    ));
    ui.label(format!(
        "Descartadas · {} por silencio · {} por altura · {} fuera del audio o del nivel",
        draft.silence, draft.mismatch, draft.outside
    ));
    if draft.pitch_uncertain > 0 || draft.quiet_retained > 0 {
        ui.colored_label(
            COLOR_TEXT_MUTED,
            format!(
                "Para revisar · {} notas sin altura confirmada · {} notas conservadas en silencio",
                draft.pitch_uncertain, draft.quiet_retained
            ),
        );
    }
    ui.label(format!(
        "{} colas recortadas por el stem · {} notas agrupadas o simplificadas",
        draft.trimmed, draft.reduced
    ));
    if draft.audio_after_score {
        ui.colored_label(
            COLOR_TEXT_MUTED,
            "Hay señal en el stem después del final de la partitura.",
        );
    }
    if !draft.affected_measures.is_empty() {
        ui.collapsing("Compases para revisar", |ui| {
            egui::ScrollArea::vertical()
                .max_height(125.0)
                .show(ui, |ui| {
                    for (measure, review) in &draft.affected_measures {
                        ui.label(format!(
                            "Compás {measure} · {} descartadas · {} dudosas",
                            review.dropped, review.uncertain
                        ));
                    }
                });
        });
    }
    let stale = reviewed.version != ProjectVersion::current(state);
    if stale {
        ui.colored_label(
            COLOR_ERROR,
            "El proyecto cambió. Analiza de nuevo antes de aplicar.",
        );
    } else if draft.notes.is_empty() {
        ui.colored_label(COLOR_ERROR, "El stem no respalda notas en este desfase. Revisa el audio elegido y la sincronización.");
    }
    let track_name = draft.instrument.track_name();
    let has_notes = target_track(&state.document.tracks, draft.instrument)
        .is_some_and(|index| !state.document.tracks[index].notes.is_empty());
    if has_notes {
        ui.checkbox(
            &mut modal.replace,
            format!("Reemplazar las notas de {track_name}"),
        );
    }
    if ui
        .add_enabled(
            !stale
                && !draft.notes.is_empty()
                && (!has_notes || modal.replace)
                && (!draft.sync.needs_review || modal.timing_reviewed),
            egui::Button::new(format!("Aplicar a {track_name}")),
        )
        .clicked()
    {
        if let Some(reviewed) = modal.reviewed.take() {
            match apply_draft(state, reviewed) {
                Ok(()) => {
                    modal.open = false;
                    modal.replace = false;
                }
                Err(error) => modal.error = Some(error),
            }
        }
    }
}

fn draw_score_selection(ui: &mut Ui, modal: &mut ScoreImportUi) {
    let Some(score) = &modal.score else { return };
    let mut part_index = modal.part;
    let part_label = |index: usize| {
        let name = &score.file.parts[index].name;
        if score
            .file
            .parts
            .iter()
            .filter(|part| part.name == *name)
            .take(2)
            .count()
            > 1
        {
            format!("{name} ({})", index + 1)
        } else {
            name.clone()
        }
    };
    if score.file.parts.len() == 1 {
        ui.label(format!("Parte del MusicXML · {}", part_label(0)));
    } else {
        egui::ComboBox::from_label("Parte del MusicXML")
            .selected_text(part_index.map_or_else(|| "Elige una parte".into(), part_label))
            .show_ui(ui, |ui| {
                for index in 0..score.file.parts.len() {
                    ui.selectable_value(&mut part_index, Some(index), part_label(index));
                }
            });
    }
    if part_index != modal.part {
        modal.part = part_index;
        modal.content = ScoreContent::All;
        reset_analysis(modal);
    }
    let Some(part) = modal.selected_part() else {
        return;
    };
    if part.voices.is_empty() {
        ui.colored_label(COLOR_TEXT_MUTED, "Esta parte no contiene notas.");
        return;
    }

    let mut content = modal.content.clone();
    if part.voices.len() > 1 {
        let staves: BTreeSet<_> = part.voices.keys().map(|voice| &voice.staff).collect();
        let label = |content: &ScoreContent| match content {
            ScoreContent::All => "Todo el instrumento".into(),
            ScoreContent::Staff(staff) => format!("Pentagrama {staff}"),
            ScoreContent::Voice(voice) if staves.len() == 1 => format!("Voz {}", voice.voice),
            ScoreContent::Voice(voice) => {
                format!("Pentagrama {} · Voz {}", voice.staff, voice.voice)
            }
        };
        egui::ComboBox::from_label("Contenido")
            .selected_text(label(&content))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut content, ScoreContent::All, label(&ScoreContent::All));
                for staff in &staves {
                    let voices: Vec<_> = part
                        .voices
                        .keys()
                        .filter(|voice| &voice.staff == *staff)
                        .collect();
                    if staves.len() > 1 {
                        let choice = ScoreContent::Staff((*staff).clone());
                        ui.selectable_value(&mut content, choice.clone(), label(&choice));
                    }
                    if voices.len() > 1 {
                        for voice in voices {
                            let choice = ScoreContent::Voice(voice.clone());
                            ui.selectable_value(&mut content, choice.clone(), label(&choice));
                        }
                    }
                }
            });
    }
    let mut drum_sounds = modal.drum_sounds.clone();
    if modal.instrument == Instrument::Drums {
        let available = part.drum_sounds(&content);
        if available.is_empty() {
            ui.colored_label(
                COLOR_TEXT_MUTED,
                "Esta selección no contiene sonidos de batería.",
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("Sonidos de batería");
                for sound in &available {
                    let name = match sound {
                        DrumSound::Kick => "Bombo",
                        DrumSound::Snare => "Caja",
                        DrumSound::HiHat => "Hi-hat",
                        DrumSound::Tom => "Toms",
                        DrumSound::Other => "Otra percusión",
                    };
                    let mut checked = drum_sounds.contains(sound);
                    if ui.checkbox(&mut checked, name).changed() {
                        if checked {
                            drum_sounds.insert(*sound);
                        } else {
                            drum_sounds.remove(sound);
                        }
                    }
                }
            });
            if available.is_disjoint(&drum_sounds) {
                ui.colored_label(COLOR_TEXT_MUTED, "Marca al menos un sonido de batería.");
            } else {
                ui.colored_label(
                    COLOR_TEXT_MUTED,
                    format!(
                        "Mínimo {} ms entre golpes separados.",
                        score_chart::DRUM_MIN_ATTACK_GAP_MS
                    ),
                );
            }
        }
    }
    if content != modal.content || drum_sounds != modal.drum_sounds {
        modal.content = content;
        modal.drum_sounds = drum_sounds;
        reset_analysis(modal);
    }
}

fn file_label(ui: &mut Ui, path: Option<&Path>) {
    let filename = path
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy());
    let label = ui.add(egui::Label::new(filename.as_deref().unwrap_or("Sin archivo")).truncate());
    if let Some(path) = path {
        label.on_hover_text(path.display().to_string());
    }
}

fn reset_analysis(modal: &mut ScoreImportUi) {
    modal.reviewed = None;
    modal.error = None;
    modal.replace = false;
    modal.agent_project = None;
    modal.timing_reviewed = false;
}

fn start_analysis(modal: &mut ScoreImportUi, state: &mut AppState, ctx: Context) {
    let (Some(score), Some(part), Some(stem)) = (&modal.score, modal.part, modal.stem.clone())
    else {
        return;
    };
    let file = Arc::clone(&score.file);
    let score = score.path.clone();
    let content = modal.content.clone();
    crate::tabs::tab_ui::finish_pending_edit(state);
    let agent_project = modal.agent_project;
    reset_analysis(modal);
    modal.agent_project = agent_project;
    let version = ProjectVersion::current(state);
    let timing = ProjectTiming::from(&state.document);
    let options = ImportOptions {
        instrument: modal.instrument,
        offset_ms: modal.offset_ms,
        use_score_timing: modal.use_score_timing
            && !has_other_track_content(state, modal.instrument),
        comparison: modal.comparison,
        drum_sounds: modal.drum_sounds.clone(),
        automatic_sync: !modal.manual_timing,
    };
    let work = ScoreWork {
        score,
        file: Some(file),
        part,
        content,
        stem,
        timing,
        options,
    };
    match Running::start(&ctx, work) {
        Ok(running) => modal.pending = Some(Pending { version, running }),
        Err(error) => modal.error = Some(error),
    }
}

fn target_track(tracks: &[Track], instrument: Instrument) -> Option<usize> {
    let target = instrument.track_name();
    tracks
        .iter()
        .position(|track| track.name.eq_ignore_ascii_case(target))
        .or_else(|| {
            let instrument = target.trim_start_matches("Expert");
            tracks.iter().position(|track| {
                editor_core::note_tools::track_matches(&track.name, "Expert", instrument)
            })
        })
}

fn apply_draft(state: &mut AppState, reviewed: Reviewed) -> Result<(), String> {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if reviewed.version != ProjectVersion::current(state) {
        return Err("El proyecto cambió durante la revisión. Vuelve a analizar.".into());
    }
    let draft = reviewed.draft;
    if draft.notes.is_empty() {
        return Err("No hay notas jugables para aplicar.".into());
    }
    let mut new = state.document.clone();
    if new.resolution == 0 {
        new.resolution = 192;
    }
    let name = draft.instrument.track_name();
    let index = target_track(&new.tracks, draft.instrument).unwrap_or_else(|| {
        new.tracks.push(Track::new(name));
        new.tracks.len() - 1
    });
    new.tracks[index].name = name.to_owned();
    let note_count = draft.notes.len();
    new.tracks[index].notes = draft.notes;
    new.active_track_index = index;
    if let Some((tempos, meters)) = draft.adopted_timing {
        new.bpm_changes = tempos;
        new.time_signatures = meters;
    }
    if let Some(offset) = draft.adopted_offset {
        new.offset = offset;
    }
    state.history.execute(
        Command::ReplaceDocument {
            old: Box::new(state.document.clone()),
            new: Box::new(new),
        },
        &mut state.document,
    );
    state.refresh_timing();
    state.selected_notes.clear();
    state.active_tab = EditorTab::Notas;
    state.set_status(
        format!("{name} · {note_count} notas importadas."),
        COLOR_SUCCESS,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::{default_time_signatures, BpmChange, Note};

    #[test]
    fn agent_generates_a_complete_track_from_an_empty_project_and_stages_it() {
        use std::fs;

        let folder = std::env::temp_dir().join(format!("score-agent-{}", Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let score = folder.join("Drums.musicxml");
        let stem = folder.join("Drums.wav");
        fs::write(
            &score,
            r#"<score-partwise>
              <part-list><score-part id="P1">
                <part-name>Drums</part-name>
                <score-instrument id="Kick"><instrument-name>Bass Drum</instrument-name></score-instrument>
                <score-instrument id="Snare"><instrument-name>Snare</instrument-name></score-instrument>
                <score-instrument id="Tom"><instrument-name>Tom</instrument-name></score-instrument>
                <score-instrument id="Hat"><instrument-name>Hi-Hat</instrument-name></score-instrument>
              </score-part></part-list>
              <part id="P1"><measure number="1">
                <attributes><divisions>4</divisions></attributes>
                <direction><sound tempo="185"/></direction>
                <note><unpitched/><instrument id="Kick"/><duration>1</duration></note>
                <note><chord/><unpitched/><instrument id="Snare"/><duration>1</duration></note>
                <note><unpitched/><instrument id="Kick"/><duration>1</duration></note>
                <note><unpitched/><instrument id="Tom"/><duration>1</duration></note>
                <note><unpitched/><instrument id="Kick"/><duration>1</duration></note>
                <note><unpitched/><instrument id="Snare"/><duration>2</duration></note>
                <note><unpitched/><instrument id="Snare"/><duration>1</duration></note>
                <note><unpitched/><instrument id="Hat"/><duration>1</duration></note>
                <note><unpitched/><duration>1</duration></note>
              </measure></part>
            </score-partwise>"#,
        )
        .unwrap();
        let samples = 16_000_u32;
        let mut wave = b"RIFF".to_vec();
        wave.extend((36 + 2 * samples).to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16_u32.to_le_bytes());
        wave.extend([1_u16, 1].into_iter().flat_map(u16::to_le_bytes));
        wave.extend([8000_u32, 16000].into_iter().flat_map(u32::to_le_bytes));
        wave.extend([2_u16, 16].into_iter().flat_map(u16::to_le_bytes));
        wave.extend(b"data");
        wave.extend((2 * samples).to_le_bytes());
        wave.extend(
            (0..samples)
                .flat_map(|i| (if i % 16 < 8 { 4000_i16 } else { -4000_i16 }).to_le_bytes()),
        );
        fs::write(&stem, wave).unwrap();

        let ctx = Context::default();
        let mut state = AppState::new();
        assert!(agent_generation(&ctx, &mut state, "generar_pista", json!({})).is_err());
        state.studio.score_import = ScoreImportUi {
            instrument: Instrument::Drums,
            stem: Some(stem),
            use_score_timing: true,
            ..Default::default()
        };
        let modal = &mut state.studio.score_import;
        modal.choose_score(score);
        assert_eq!(modal.part, Some(0));
        assert_eq!(
            modal.drum_sounds,
            BTreeSet::from([DrumSound::Kick, DrumSound::Snare])
        );
        modal.agent_project = Some(state.document.id);
        assert!(agent_generation(
            &ctx,
            &mut state,
            "generar_pista",
            json!({"path": "otro.wav"})
        )
        .is_err());
        let started = agent_generation(&ctx, &mut state, "generar_pista", json!({})).unwrap();
        assert_eq!(started["estado"], "analizando");
        let pending = state.studio.score_import.pending.take().unwrap();
        let draft = pending
            .running
            .wait()
            .unwrap();
        assert_eq!(draft.reduced, 5);
        state.studio.score_import.reviewed = Some(Reviewed {
            version: pending.version,
            draft,
        });
        let status = agent_generation(&ctx, &mut state, "estado_generacion", json!({})).unwrap();
        assert_eq!(status["ataques_partitura"], 8);
        assert_eq!(status["ataques"], 3);
        assert_eq!(status["estado"], "pendiente de revisión");
        assert!(state
            .document
            .tracks
            .iter()
            .all(|track| track.notes.is_empty()));
        let reviewed = state.studio.score_import.reviewed.take().unwrap();
        apply_draft(&mut state, reviewed).unwrap();
        assert_eq!(state.document.active_track().unwrap().name, "ExpertDrums");
        assert_eq!(
            state
                .document
                .active_track()
                .unwrap()
                .notes
                .iter()
                .map(|note| (note.tick, note.lane))
                .collect::<Vec<_>>(),
            [(0, 0), (0, 2), (192, 1), (288, 2)]
        );
        assert!(state.undo());
        assert!(state
            .document
            .tracks
            .iter()
            .all(|track| track.notes.is_empty()));

        let modal = &mut state.studio.score_import;
        reset_analysis(modal);
        modal.drum_sounds = BTreeSet::from([DrumSound::Tom]);
        modal.agent_project = Some(state.document.id);
        agent_generation(&ctx, &mut state, "generar_pista", json!({})).unwrap();
        let draft = state
            .studio
            .score_import
            .pending
            .take()
            .unwrap()
            .running
            .wait()
            .unwrap();
        assert_eq!(draft.notes.len(), 1);
        assert_eq!((draft.notes[0].tick, draft.notes[0].lane), (96, 3));

        // Reimport through MCP with a stale checked tempo option. The second
        // instrument must preserve the already authored piano and its clock.
        let mut piano = Track::new("ExpertKeyboard");
        piano.notes.push(Note::new_hold(192, 0, 96));
        state.document.tracks.push(piano.clone());
        let original_tempos = state.document.bpm_changes.clone();
        let original_offset = state.document.offset;
        let modal = &mut state.studio.score_import;
        reset_analysis(modal);
        modal.use_score_timing = true;
        modal.agent_project = Some(state.document.id);
        agent_generation(&ctx, &mut state, "generar_pista", json!({})).unwrap();
        let pending = state.studio.score_import.pending.take().unwrap();
        let draft = pending
            .running
            .wait()
            .unwrap();
        assert!(draft.adopted_timing.is_none() && draft.adopted_offset.is_none());
        apply_draft(
            &mut state,
            Reviewed {
                version: pending.version,
                draft,
            },
        )
        .unwrap();
        assert_eq!(state.document.bpm_changes, original_tempos);
        assert_eq!(state.document.offset, original_offset);
        assert_eq!(
            state.document.tracks.iter().find(|t| t.id == piano.id),
            Some(&piano)
        );
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn applies_score_timing_and_the_requested_track_in_one_undo_step() {
        let mut state = AppState::new();
        state.document.tracks[0].name = "ExpertKeys".into();
        state.document.tracks[0].notes.push(Note::new_tap(42, 0));
        let old_id = state.document.tracks[0].id;
        let version = ProjectVersion::current(&state);
        let draft = Draft {
            part_name: "Keys".into(),
            adopted_offset: None,
            sync: Default::default(),
            instrument: Instrument::Keyboard,
            notes: vec![Note::new_tap(100, 2)],
            adopted_timing: Some((
                vec![BpmChange {
                    tick: 0,
                    bpm: 130.0,
                }],
                default_time_signatures(),
            )),
            score_bpm: 130.0,
            score_notes: 1,
            score_attacks: 1,
            silence: 0,
            mismatch: 0,
            pitch_uncertain: 0,
            quiet_retained: 0,
            outside: 0,
            trimmed: 0,
            reduced: 0,
            affected_measures: Default::default(),
            audio_after_score: false,
        };
        apply_draft(&mut state, Reviewed { version, draft }).unwrap();
        assert_eq!(state.document.tracks.len(), 1);
        assert_eq!(state.document.tracks[0].id, old_id);
        assert_eq!(state.document.tracks[0].notes[0].tick, 100);
        assert_eq!(state.timing.bpm_at_tick(0), 130.0);
        assert!(state.undo());
        assert_eq!(state.document.tracks[0].name, "ExpertKeys");
        assert_eq!(state.document.tracks[0].notes[0].tick, 42);
        assert_eq!(state.timing.bpm_at_tick(0), 120.0);
    }
}
