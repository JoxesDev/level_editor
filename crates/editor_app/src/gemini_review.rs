use crate::compact::FitScreen;
use crate::{
    agent_bridge::AgentBridge,
    agent_wire::Reply,
    app_state::{AppState, EditorTab},
    theme::{COLOR_ERROR, COLOR_SUCCESS, COLOR_TEXT_MUTED},
};
use editor_core::{
    commands::Command,
    document::{Note, ProjectDocument},
};
use egui::{Context, Ui};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Default)]
pub struct ReviewUi {
    pub(crate) open: bool,
    snapshot: Option<Snapshot>,
    response: String,
    review: Option<Review>,
    selected: Vec<bool>,
    error: Option<String>,
    copied: bool,
    agent_mode: bool,
    bridge: Option<AgentBridge>,
}

struct Snapshot {
    request: Uuid,
    project: Uuid,
    revision: u64,
    track_index: usize,
}

impl Snapshot {
    fn new(doc: &ProjectDocument, track_index: usize) -> Self {
        Self {
            request: Uuid::new_v4(),
            project: doc.id,
            revision: doc.revision,
            track_index,
        }
    }

    fn matches(&self, doc: &ProjectDocument) -> bool {
        self.project == doc.id && self.revision == doc.revision
    }

    fn prompt(&self, doc: &ProjectDocument) -> Result<String, serde_json::Error> {
        let Some(track) = doc.tracks.get(self.track_index) else {
            return Ok(String::new());
        };
        let notes: Vec<_> = track
            .notes
            .iter()
            .map(|n| (n.tick, n.lane, n.length))
            .collect();
        let context = serde_json::to_string(&serde_json::json!({
            "solicitud": self.request,
            "pista": track.name,
            "resolucion": doc.resolution,
            "desfase_segundos": doc.offset,
            "tempos": doc.bpm_changes,
            "compases": doc.time_signatures,
            "notas": notes,
        }))?;
        Ok(format!(
            r#"Compará el stem adjunto y, si hay MusicXML, la partitura con esta pista del juego. Si ya preparaste un informe en esta conversación, úsalo como referencia y valida cada propuesta con los datos de esta pista.
Cada nota del chart es [tick, carril, duración en ticks]. El tick identifica el comienzo exacto.
Proponé eliminar solo golpes claramente espurios o cambiar de carril cuando el timbre y el patrón lo justifiquen.
Conservá los ticks y las duraciones de las notas restantes. Carriles 0 y 1 se juegan con la mano izquierda, y 2, 3 y 4 con la derecha. No propongas dos golpes simultáneos para la misma mano.
Si un golpe, la sincronización o el timbre es dudoso, incluilo como observación y no como cambio.
Usá el tick y el carril exactos de una nota existente en cada cambio. Usá "eliminar" o "cambiar_carril". En "cambiar_carril" agregá "destino" con el nuevo carril (0 a 4). Usá "observaciones" para los puntos a escuchar, con un tick exacto o aproximado y el motivo.
Respondé solo con JSON. Copiá el valor de "solicitud" sin modificar. Esquema de ejemplo:
{{"solicitud":"UUID recibido","cambios":[{{"accion":"eliminar","tick":123,"carril":3,"motivo":"Motivo audible"}}],"observaciones":[{{"tick":456,"motivo":"Qué escuchar"}}]}}
Devolvé una lista vacía de cambios si el audio no permite confirmarlos.

Datos de la pista:
{context}"#,
        ))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    solicitud: Uuid,
    cambios: Vec<Change>,
    #[serde(default)]
    observaciones: Vec<Observation>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "accion", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Eliminar {
        tick: i64,
        carril: u32,
        motivo: String,
    },
    CambiarCarril {
        tick: i64,
        carril: u32,
        destino: u32,
        motivo: String,
    },
}

impl Change {
    fn source(&self) -> (i64, u32) {
        match self {
            Self::Eliminar { tick, carril, .. } | Self::CambiarCarril { tick, carril, .. } => {
                (*tick, *carril)
            }
        }
    }

    fn reason(&self) -> &str {
        match self {
            Self::Eliminar { motivo, .. } | Self::CambiarCarril { motivo, .. } => motivo,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    tick: i64,
    motivo: String,
}

fn decode_review(response: &str, request: Uuid, notes: &[Note]) -> Result<Review, String> {
    let input = response.trim().trim_start_matches('\u{feff}').trim_start();
    let input = input
        .strip_prefix("```json")
        .or_else(|| input.strip_prefix("```"))
        .and_then(|body| body.trim_end().strip_suffix("```"))
        .unwrap_or(input);
    let review: Review = serde_json::from_str(input)
        .map_err(|error| format!("Pega la respuesta JSON del análisis. {error}"))?;
    if review.solicitud != request {
        return Err(
            "La respuesta pertenece a otra solicitud. Copia la instrucción de esta ventana.".into(),
        );
    }

    let mut available = BTreeMap::new();
    for note in notes {
        *available.entry((note.tick, note.lane)).or_insert(0_usize) += 1;
    }
    let mut seen = BTreeSet::new();
    for change in &review.cambios {
        let (tick, lane) = change.source();
        if lane > 4 || available.get(&(tick, lane)) != Some(&1) {
            return Err(format!(
                "No hay una nota única en el tick {tick}, carril {lane}."
            ));
        }
        if !seen.insert((tick, lane)) {
            return Err(format!(
                "Hay más de un cambio para el tick {tick}, carril {lane}."
            ));
        }
        if let Change::CambiarCarril { destino, .. } = change {
            if *destino > 4 || *destino == lane {
                return Err(format!("Carril de destino inválido para el tick {tick}."));
            }
        }
        if change.reason().trim().is_empty() {
            return Err(format!("Falta el motivo del cambio en el tick {tick}."));
        }
    }
    if review
        .observaciones
        .iter()
        .any(|item| item.tick < 0 || item.motivo.trim().is_empty())
    {
        return Err("Una observación tiene un tick negativo o no tiene motivo.".into());
    }
    Ok(review)
}

fn apply_changes(
    notes: &[Note],
    changes: &[Change],
    selected: &[bool],
) -> Result<Vec<Note>, String> {
    let changes: BTreeMap<_, _> = changes
        .iter()
        .zip(selected)
        .filter_map(|(change, &selected)| selected.then_some((change.source(), change)))
        .collect();
    let mut moved = Vec::new();
    let mut result = Vec::with_capacity(notes.len());
    for original in notes {
        let mut note = original.clone();
        match changes.get(&(note.tick, note.lane)) {
            Some(Change::Eliminar { .. }) => continue,
            Some(Change::CambiarCarril { destino, .. }) => {
                note.lane = *destino;
                moved.push(note.clone());
            }
            None => {}
        }
        result.push(note);
    }
    for note in &moved {
        if result.iter().any(|other| {
            if other.id == note.id {
                return false;
            }
            let lane = if other.lane == 7 { 0 } else { other.lane };
            let same_hand = lane <= 4 && (lane < 2) == (note.lane < 2);
            (same_hand && other.tick == note.tick)
                || (lane == note.lane
                    && other.tick < note.end_tick()
                    && note.tick < other.end_tick())
        }) {
            return Err(format!(
                "El cambio en el tick {} deja dos notas para la misma mano o solapa un hold. Revisa los cambios marcados.",
                note.tick
            ));
        }
    }
    Ok(result)
}

pub fn open(state: &mut AppState) {
    crate::tabs::tab_ui::finish_pending_edit(state);
    let stale = state
        .studio
        .gemini_review
        .snapshot
        .as_ref()
        .is_some_and(|s| !s.matches(&state.document));
    if stale || state.studio.gemini_review.snapshot.is_none() {
        let track = state.document.active_track_index;
        state.studio.gemini_review = ReviewUi {
            snapshot: state
                .document
                .tracks
                .get(track)
                .map(|_| Snapshot::new(&state.document, track)),
            ..Default::default()
        };
    }
    state.studio.gemini_review.open = true;
    state.studio.gemini_review.agent_mode = false;
    state.studio.gemini_review.bridge = None;
}

pub fn open_agent(state: &mut AppState) {
    open(state);
    state.studio.gemini_review.agent_mode = true;
}

pub fn render(ctx: &Context, state: &mut AppState) {
    if !state.studio.gemini_review.open {
        return;
    }
    let mut review = std::mem::take(&mut state.studio.gemini_review);
    let mut open = true;
    if review
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| !snapshot.matches(&state.document))
    {
        review.bridge = None;
    }
    let title = if review.agent_mode {
        "Revisar con agente (MCP)"
    } else {
        "Revisar chart con Gemini"
    };
    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .default_width(600.0)
        .vscroll(true)
        .fit(ctx).show(ctx, |ui| draw(ui, state, &mut review));
    review.open &= open;
    if !review.open {
        review.bridge = None;
    }
    if let Some(incoming) = review
        .bridge
        .as_ref()
        .and_then(|bridge| bridge.inbox.try_recv().ok())
    {
        let tool = incoming.request.tool.as_str();
        let result = if matches!(tool, "generar_pista" | "estado_generacion") {
            crate::score_import::agent_generation(ctx, state, tool, incoming.request.arguments)
        } else {
            handle_agent_request(state, &mut review, tool, incoming.request.arguments)
        };
        let _ = incoming.reply.send(result);
        ctx.request_repaint();
    }
    state.studio.gemini_review = review;
}

fn draw(ui: &mut Ui, state: &mut AppState, view: &mut ReviewUi) {
    let doc = &state.document;
    let Some(snapshot) = &view.snapshot else {
        ui.label("Abre un chart con una pista para revisar.");
        return;
    };
    if !snapshot.matches(doc) {
        ui.colored_label(
            COLOR_TEXT_MUTED,
            "El chart cambió. Prepara una nueva solicitud para revisar la versión actual.",
        );
        if ui.button("Preparar nueva solicitud").clicked() {
            *view = ReviewUi {
                open: true,
                agent_mode: view.agent_mode,
                snapshot: doc
                    .active_track()
                    .map(|_| Snapshot::new(doc, doc.active_track_index)),
                ..Default::default()
            };
        }
        return;
    }
    let mut track_index = snapshot.track_index.min(doc.tracks.len().saturating_sub(1));
    let Some(current_track) = doc.tracks.get(track_index) else {
        ui.label("No hay pistas disponibles.");
        return;
    };
    egui::ComboBox::from_label("Pista")
        .selected_text(&current_track.name)
        .show_ui(ui, |ui| {
            for (index, track) in doc.tracks.iter().enumerate() {
                ui.selectable_value(&mut track_index, index, &track.name);
            }
        });
    if track_index != snapshot.track_index {
        *view = ReviewUi {
            open: true,
            agent_mode: view.agent_mode,
            snapshot: Some(Snapshot::new(doc, track_index)),
            ..Default::default()
        };
    }
    let snapshot = view.snapshot.as_ref().unwrap();
    let Some(notes) = doc.tracks.get(snapshot.track_index).map(|t| &t.notes) else {
        ui.label("La pista seleccionada ya no existe.");
        return;
    };
    if notes.is_empty() && !view.agent_mode {
        ui.label("Esta pista todavía no tiene notas.");
        return;
    }

    if view.agent_mode {
        if ui.button("Configurar generación…").clicked() {
            crate::score_import::open(state);
        }
        if view.bridge.is_some() {
            ui.label(
                "Pista compartida. Puedes pedirle al agente que lea el chart y envíe propuestas.",
            );
            if ui.button("Dejar de compartir").clicked() {
                view.bridge = None;
            }
        } else if ui.button("Compartir pista").clicked() {
            match AgentBridge::start(ui.ctx().clone()) {
                Ok(bridge) => {
                    view.bridge = Some(bridge);
                    view.error = None;
                }
                Err(error) => view.error = Some(error.to_string()),
            }
        }
        ui.small("Para revisar un stem, selecciona su forma de onda en Multipista.");
    } else {
        draw_paste(ui, view, doc);
    }
    if let Some(error) = &view.error {
        ui.colored_label(COLOR_ERROR, error);
    }
    draw_review(ui, state, view);
}

fn draw_paste(ui: &mut Ui, view: &mut ReviewUi, doc: &ProjectDocument) {
    let snapshot = view.snapshot.as_ref().unwrap();
    ui.label(
        "Pega la instrucción en Gemini web y adjunta el stem. Puedes adjuntar también el MusicXML.",
    );
    if ui.button("Copiar instrucción para Gemini").clicked() {
        match snapshot.prompt(doc) {
            Ok(prompt) => {
                ui.output_mut(|out| out.copied_text = prompt);
                view.copied = true;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
    }
    if view.copied {
        ui.small("Instrucción copiada.");
    }
    if ui
        .add(
            egui::TextEdit::multiline(&mut view.response)
                .hint_text("Pega aquí el JSON que respondió Gemini")
                .desired_rows(5)
                .desired_width(f32::INFINITY)
                .code_editor(),
        )
        .changed()
    {
        view.review = None;
        view.selected.clear();
        view.error = None;
    }
    if ui
        .add_enabled(
            !view.response.trim().is_empty(),
            egui::Button::new("Revisar respuesta"),
        )
        .clicked()
    {
        let Some(track) = doc.tracks.get(snapshot.track_index) else {
            view.error = Some("La pista seleccionada ya no existe.".into());
            return;
        };
        match decode_review(
            &view.response,
            snapshot.request,
            &track.notes,
        ) {
            Ok(review) => {
                view.selected = vec![false; review.cambios.len()];
                view.review = Some(review);
                view.error = None;
            }
            Err(error) => view.error = Some(error),
        }
    }
}

fn draw_review(ui: &mut Ui, state: &mut AppState, view: &mut ReviewUi) {
    if view.agent_mode && view.review.is_some() && ui.button("Descartar propuesta").clicked() {
        view.review = None;
        view.selected.clear();
        view.error = None;
        return;
    }
    let Some(review) = &view.review else {
        return;
    };
    let snapshot = view.snapshot.as_ref().unwrap();
    ui.separator();
    let mut seek = None;
    ui.strong(format!("{} cambios propuestos", review.cambios.len()));
    for (change, selected) in review.cambios.iter().zip(&mut view.selected) {
        let (tick, lane) = change.source();
        ui.horizontal(|ui| {
            let action = match change {
                Change::Eliminar { .. } => format!("Quitar del carril {lane}"),
                Change::CambiarCarril { destino, .. } => format!("Carril {lane} → {destino}"),
            };
            ui.checkbox(selected, action);
            if tick_button(ui, state, tick) {
                seek = Some(tick);
            }
        });
        ui.label(change.reason());
    }
    if !review.observaciones.is_empty() {
        ui.collapsing("Puntos para escuchar", |ui| {
            for observation in &review.observaciones {
                if tick_button(ui, state, observation.tick) {
                    seek = Some(observation.tick);
                }
                ui.label(&observation.motivo);
            }
        });
    }
    let track_index = snapshot.track_index;
    if let Some(tick) = seek {
        state.document.active_track_index = track_index;
        state.active_tab = EditorTab::Notas;
        state.selected_notes.clear();
        state.audio.seek(state.timing.tick_to_seconds(tick));
    }
    let count = view.selected.iter().filter(|&&selected| selected).count();
    if ui
        .add_enabled(
            count > 0,
            egui::Button::new(format!("Aplicar cambios marcados ({count})")),
        )
        .clicked()
    {
        match commit_review(state, snapshot, review, &view.selected) {
            Ok(()) => {
                state.set_status(
                    format!("{count} cambios de la revisión aplicados."),
                    COLOR_SUCCESS,
                );
                *view = ReviewUi::default();
            }
            Err(error) => view.error = Some(error),
        }
    }
}

fn handle_agent_request(state: &AppState, view: &mut ReviewUi, tool: &str, args: Value) -> Reply {
    let doc = &state.document;
    let snapshot = view
        .snapshot
        .as_ref()
        .filter(|snapshot| snapshot.matches(doc))
        .ok_or("El chart cambió. Comparte la pista de nuevo.")?;
    let Some(track) = doc.tracks.get(snapshot.track_index) else {
        return Err("La pista seleccionada ya no existe. Comparte la pista de nuevo.".into());
    };
    match tool {
        "leer_chart" => {
            #[derive(Deserialize)]
            #[serde(default, deny_unknown_fields)]
            struct Page {
                desde: usize,
                limite: usize,
            }
            impl Default for Page {
                fn default() -> Self {
                    Self {
                        desde: 0,
                        limite: 150,
                    }
                }
            }
            let page: Page = serde_json::from_value(args).map_err(|error| error.to_string())?;
            if !(1..=300).contains(&page.limite) || page.desde > track.notes.len() {
                return Err("Índice o límite de notas fuera de rango.".into());
            }
            let until = (page.desde + page.limite).min(track.notes.len());
            let notes: Vec<_> = track.notes[page.desde..until]
                .iter()
                .map(|note| (note.tick, note.lane, note.length))
                .collect();
            Ok(json!({
                "solicitud": snapshot.request,
                "pista": track.name,
                "resolucion": doc.resolution,
                "desfase_segundos": doc.offset,
                "tempos": doc.bpm_changes,
                "compases": doc.time_signatures,
                "total_notas": track.notes.len(),
                "notas": notes,
                "siguiente": (until < track.notes.len()).then_some(until),
                "forma_de_onda": state.waveform_stem_id(),
            }))
        }
        "leer_stem" => stem_window(state, args),
        "proponer_cambios" => {
            if view.review.is_some() {
                return Err("Ya hay una propuesta en el panel. Espera a que el usuario la aplique o la descarte.".into());
            }
            let review = decode_review(&args.to_string(), snapshot.request, &track.notes)?;
            let result = json!({"estado": "pendiente de revisión", "cambios": review.cambios.len(), "observaciones": review.observaciones.len()});
            view.selected = vec![false; review.cambios.len()];
            view.review = Some(review);
            view.error = None;
            Ok(result)
        }
        _ => Err("Herramienta desconocida.".into()),
    }
}

fn stem_window(state: &AppState, args: Value) -> Reply {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Window {
        inicio: f64,
        fin: f64,
    }
    let range: Window = serde_json::from_value(args).map_err(|error| error.to_string())?;
    let wave = state
        .waveform
        .as_ref()
        .filter(|wave| wave.sample_rate > 0)
        .ok_or("Carga el stem y selecciona su forma de onda en Multipista.")?;
    if range.inicio < 0.0
        || range.inicio >= f64::from(wave.duration_seconds)
        || range.fin <= range.inicio
        || range.fin - range.inicio > 12.0
    {
        return Err("Selecciona un intervalo dentro del audio de hasta 12 segundos.".into());
    }
    let interval = f64::from((wave.sample_rate / 100).max(1)) / f64::from(wave.sample_rate);
    let from = (range.inicio / interval).floor() as usize;
    let until = ((range.fin / interval).ceil() as usize).min(wave.peaks_100hz.len());
    let peaks: Vec<_> = wave
        .peaks_100hz
        .get(from..until)
        .unwrap_or_default()
        .chunks(2)
        .map(|chunk| {
            chunk
                .iter()
                .map(|p| p.min.abs().max(p.max.abs()))
                .fold(0.0_f32, f32::max)
        })
        .collect();
    Ok(json!({
        "stem": state.waveform_stem_id(), "duracion": wave.duration_seconds,
        "inicio": from as f64 * interval, "intervalo_segundos": interval * 2.0, "picos": peaks
    }))
}

fn tick_button(ui: &mut Ui, state: &AppState, tick: i64) -> bool {
    let sec = state.timing.tick_to_seconds(tick).max(0.0);
    let minute = sec as u64 / 60;
    ui.small_button(format!("Ir al tick {tick} · {minute}:{:05.2}", sec % 60.0))
        .clicked()
}

fn commit_review(
    state: &mut AppState,
    snapshot: &Snapshot,
    review: &Review,
    selected: &[bool],
) -> Result<(), String> {
    crate::tabs::tab_ui::finish_pending_edit(state);
    if !snapshot.matches(&state.document) {
        return Err("El chart cambió antes de aplicar la revisión.".into());
    }
    let old_notes = state.document.tracks[snapshot.track_index].notes.clone();
    let new_notes = apply_changes(&old_notes, &review.cambios, selected)?;
    state.history.execute(
        Command::ReplaceNotes {
            track_index: snapshot.track_index,
            old_notes,
            new_notes,
        },
        &mut state.document,
    );
    state.document.active_track_index = snapshot.track_index;
    state.active_tab = EditorTab::Notas;
    state.selected_notes.clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::Track;
    use editor_formats::chart_format::{parse_chart, serialize_chart};
    use serde_json::json;
    use std::{fs, thread};

    fn sample() -> AppState {
        let mut state = AppState::new();
        let mut drums = Track::new("ExpertDrums");
        drums.notes = vec![
            Note::new_tap(13560, 3),
            Note::new_hold(13584, 3, 18),
            Note::new_tap(13608, 4),
            Note::new_tap(33528, 1),
            Note::new_tap(33528, 3),
        ];
        state.document.tracks.push(drums);
        state
    }

    #[test]
    fn agent_reads_shared_chart_and_stages_edits_without_touching_notes() {
        let mut state = sample();
        state.waveform = Some(editor_audio::WaveformData {
            duration_seconds: 0.04,
            sample_rate: 8000,
            peaks_100hz: vec![
                editor_audio::WaveformPeak {
                    min: -0.6,
                    max: 0.2,
                },
                editor_audio::WaveformPeak {
                    min: -0.1,
                    max: 0.9,
                },
                editor_audio::WaveformPeak::default(),
                editor_audio::WaveformPeak::default(),
            ],
            ..Default::default()
        });
        let dir = std::env::temp_dir().join(format!("chart-agent-{}", Uuid::new_v4()));
        let path = dir.join("bridge.json");
        let mut view = ReviewUi {
            agent_mode: true,
            snapshot: Some(Snapshot::new(&state.document, 1)),
            ..Default::default()
        };
        let bridge = AgentBridge::start_at(Context::default(), path.clone()).unwrap();
        assert!(AgentBridge::start_at(Context::default(), path.clone()).is_err());
        let call = |view: &mut ReviewUi, tool: &'static str, arguments: Value| {
            thread::scope(|scope| {
                let client = scope.spawn(|| crate::agent_wire::call_editor(&path, tool, arguments));
                let incoming = bridge
                    .inbox
                    .recv_timeout(crate::agent_wire::TIMEOUT)
                    .unwrap();
                incoming
                    .reply
                    .send(handle_agent_request(
                        &state,
                        view,
                        &incoming.request.tool,
                        incoming.request.arguments,
                    ))
                    .unwrap();
                client.join().unwrap()
            })
        };
        let chart = call(&mut view, "leer_chart", json!({"limite": 2})).unwrap();
        assert_eq!(chart["pista"], "ExpertDrums");
        assert_eq!(chart["notas"], json!([[13560, 3, 0], [13584, 3, 18]]));
        assert_eq!(chart["siguiente"], 2);
        let wave = call(&mut view, "leer_stem", json!({"inicio": 0.0, "fin": 0.04})).unwrap();
        assert!(wave["picos"][0].as_f64().unwrap() > 0.89);
        let response = json!({
            "solicitud": chart["solicitud"],
            "cambios": [{"accion":"eliminar","tick":13560,"carril":3,"motivo":"Golpe duplicado"}]
        });
        assert!(call(&mut view, "proponer_cambios", response.clone()).is_ok());
        assert!(call(&mut view, "proponer_cambios", response).is_err());
        assert_eq!(view.selected, [false]);
        assert_eq!(state.document.tracks[1].notes.len(), 5);
        drop(bridge);
        assert!(crate::agent_wire::call_editor(&path, "leer_chart", json!({})).is_err());
        fs::remove_file(path.with_extension("lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn selected_edits_preserve_note_identity_and_timing_through_export_and_history() {
        let mut state = sample();
        let snapshot = Snapshot::new(&state.document, 1);
        let before = state.document.tracks.clone();
        let prompt = snapshot.prompt(&state.document).unwrap();
        assert!(prompt.contains(&snapshot.request.to_string()));
        assert!(prompt.contains("[13584,3,18]"));
        assert!(prompt.contains("ExpertDrums"));

        let response = json!({
            "solicitud": snapshot.request,
            "cambios": [
                {"accion": "eliminar", "tick": 13560, "carril": 3, "motivo": "Posible golpe doble"},
                {"accion": "cambiar_carril", "tick": 13584, "carril": 3, "destino": 1, "motivo": "Caja"},
                {"accion": "eliminar", "tick": 13608, "carril": 4, "motivo": "Residuo"},
            ],
            "observaciones": [{"tick": 33528, "motivo": "Escuchar el grupo"}]
        });
        let review = decode_review(
            &format!("```json\n{response}\n```"),
            snapshot.request,
            &before[1].notes,
        )
        .unwrap();
        commit_review(&mut state, &snapshot, &review, &[true, true, false]).unwrap();
        assert_eq!(state.document.tracks[0], before[0]);
        let edited = state.document.tracks[1].notes.clone();
        assert_eq!(edited.len(), 4);
        assert_eq!(edited[0].id, before[1].notes[1].id);
        assert_eq!(
            (edited[0].tick, edited[0].lane, edited[0].length),
            (13584, 1, 18)
        );
        assert_eq!(edited[1], before[1].notes[2]);
        assert!(commit_review(&mut state, &snapshot, &review, &[false, false, true]).is_err());

        let reopened = parse_chart(&serialize_chart(&state.document)).unwrap();
        let reloaded = reopened
            .tracks
            .iter()
            .find(|track| track.name == "ExpertDrums")
            .unwrap();
        let positions = |notes: &[Note]| {
            notes
                .iter()
                .map(|n| (n.tick, n.lane, n.length))
                .collect::<Vec<_>>()
        };
        assert_eq!(positions(&reloaded.notes), positions(&edited));
        assert!(state.undo());
        assert_eq!(state.document.tracks, before);
        assert!(state.redo());
        assert_eq!(state.document.tracks[1].notes, edited);
    }

    #[test]
    fn rejects_other_requests_unknown_notes_and_hand_conflicts() {
        let mut state = sample();
        let snapshot = Snapshot::new(&state.document, 1);
        let before = state.document.tracks[1].notes.clone();
        let mut response = json!({
            "solicitud": Uuid::new_v4(),
            "cambios": [
                {"accion": "cambiar_carril", "tick": 33528, "carril": 3, "destino": 0, "motivo": "Caja"},
                {"accion": "eliminar", "tick": 33528, "carril": 1, "motivo": "Percusión duplicada"}
            ]
        });
        let decode = |response: &serde_json::Value| {
            decode_review(&response.to_string(), snapshot.request, &before)
        };
        assert!(decode(&response).is_err());
        response["solicitud"] = json!(snapshot.request);
        response["cambios"][0]["tick"] = json!(99999);
        assert!(decode(&response).is_err());
        response["cambios"][0]["tick"] = json!(33528);
        let review = decode(&response).unwrap();
        assert!(commit_review(&mut state, &snapshot, &review, &[true, false]).is_err());
        assert_eq!(state.document.tracks[1].notes, before);
        commit_review(&mut state, &snapshot, &review, &[true, true]).unwrap();
        assert_eq!(state.document.tracks[1].notes.last().unwrap().lane, 0);
    }

    #[test]
    fn moving_a_note_inside_a_hold_is_rejected() {
        let notes = [Note::new_hold(192, 1, 100), Note::new_tap(240, 3)];
        let change = Change::CambiarCarril {
            tick: 240,
            carril: 3,
            destino: 1,
            motivo: "Caja".into(),
        };
        assert!(apply_changes(&notes, &[change], &[true]).is_err());
    }
}
