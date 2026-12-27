use crate::beat_format::BeatFile;
use crate::song_config::SongConfig;
use editor_core::document::*;
use editor_platform::fs;
use std::path::Path;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("Formato inválido: {0}")]
    Invalid(String),
    #[error("Error de E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("Error al deserializar JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Archivo chart.beat no encontrado en: {0}")]
    ChartNotFound(String),
}

pub fn convert_beat_file_to_document(
    beat: BeatFile,
    song_cfg: Option<SongConfig>,
) -> ProjectDocument {
    let bpm_changes = beat
        .bpm_changes
        .into_iter()
        .map(|b| BpmChange {
            tick: b.tick,
            bpm: b.bpm,
        })
        .collect();

    let mut doc = ProjectDocument {
        title: if !beat.config.title.is_empty() {
            beat.config.title.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.title.clone()
        } else {
            "Sin Título".to_string()
        },
        artist: if !beat.config.artist.is_empty() {
            beat.config.artist.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.artist.clone()
        } else {
            "Artista Desconocido".to_string()
        },
        audio_file: if !beat.config.audio_file.is_empty() {
            beat.config.audio_file.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.audio_file.clone()
        } else {
            "song.mp3".to_string()
        },
        background_file: if let Some(background) = &beat.config.background_file {
            background.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.background_file.clone()
        } else {
            String::new()
        },
        font_file: if let Some(font) = &beat.config.font_file {
            font.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.font_file.clone()
        } else {
            String::new()
        },
        ui_layout: beat
            .config
            .ui_layout
            .clone()
            .or_else(|| song_cfg.as_ref().and_then(|config| config.ui_layout.clone())),
        theme_color: if !beat.config.theme_color.is_empty() {
            beat.config.theme_color.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.theme_color.clone()
        } else {
            "#00d2ff".to_string()
        },
        elements_color: if !beat.config.elements_color.is_empty() {
            beat.config.elements_color.clone()
        } else if let Some(ref cfg) = song_cfg {
            cfg.elements_color.clone()
        } else {
            "#ffffff".to_string()
        },
        resolution: if beat.metadata.resolution > 0 {
            beat.metadata.resolution
        } else {
            192
        },
        offset: beat.metadata.offset,
        bpm_changes,
        ..Default::default()
    };
    if doc.bpm_changes.is_empty() {
        doc.bpm_changes.push(BpmChange {
            tick: 0,
            bpm: 120.0,
        });
    }

    // Events
    doc.events = beat
        .events
        .into_iter()
        .map(|e| ChartEvent {
            id: Uuid::new_v4(),
            tick: e.tick,
            event_name: e.event_name,
        })
        .collect();

    // Tracks
    doc.tracks = beat
        .tracks
        .into_iter()
        .map(|t| Track {
            id: Uuid::new_v4(),
            name: t.name,
            star_power_phrases: Vec::new(),
            notes: t
                .notes
                .into_iter()
                .map(|n| Note {
                    id: Uuid::new_v4(),
                    tick: n.tick,
                    lane: n.lane,
                    length: n.length,
                })
                .collect(),
        })
        .collect();

    if doc.tracks.is_empty() {
        doc.tracks.push(Track::new("ExpertKeyboard"));
    }
    doc.active_track_index = 0;

    // Lyrics
    doc.lyrics.main = beat
        .lyrics
        .into_iter()
        .map(|l| LyricsLine {
            time: l.time,
            text: l.text,
            words: l
                .words
                .into_iter()
                .map(|w| LyricsWord {
                    time: w.time,
                    duration: w.duration,
                    text: w.text,
                    anim: w.anim,
                    position: w.position,
                    scale: w.scale,
                })
                .collect(),
            anim: l.anim,
        })
        .collect();

    doc.unknown_fields = beat.unknown_fields;
    if let Some(editorial) = doc.unknown_fields.get("editorData") {
        if let Some(value) = editorial.get("timeSignatures") {
            if let Ok(signatures) =
                serde_json::from_value::<Vec<TimeSignatureChange>>(value.clone())
            {
                let valid: Vec<_> = signatures
                    .into_iter()
                    .filter(|s| {
                        s.tick >= 0
                            && s.numerator > 0
                            && s.numerator <= 64
                            && s.denominator_power <= 6
                    })
                    .collect();
                if !valid.is_empty() {
                    doc.time_signatures = valid;
                }
            }
        }
        if let Some(value) = editorial.get("songMetadata") {
            if let Ok(metadata) = serde_json::from_value(value.clone()) {
                doc.song_metadata = metadata;
            }
        }
        if let Some(value) = editorial.get("lyrics") {
            if let Ok(lyrics) = serde_json::from_value(value.clone()) {
                doc.lyrics = lyrics;
            }
        }
        if let Some(value) = editorial.get("coverFile") {
            if let Ok(cover) = serde_json::from_value(value.clone()) {
                doc.cover_file = cover;
            }
        }
        if let Some(phrases) = editorial.get("starPower").and_then(|v| v.as_object()) {
            for track in &mut doc.tracks {
                if let Some(value) = phrases.get(&track.name) {
                    track.star_power_phrases =
                        serde_json::from_value(value.clone()).unwrap_or_default();
                }
            }
        }
        if let Some(value) = editorial.get("starPowerByTrack") {
            if let Ok(phrases) = serde_json::from_value::<Vec<Vec<StarPowerPhrase>>>(value.clone())
            {
                for (track, phrases) in doc.tracks.iter_mut().zip(phrases) {
                    track.star_power_phrases = phrases;
                }
            }
        }
    }

    doc.lyrics.disable_default_pop = beat.disable_lyric_pop;
    if let Some(dialogue) = beat.sans_dialogue {
        doc.lyrics.sans_dialogue = Some(dialogue);
    } else if let Some(dialogue) = &mut doc.lyrics.sans_dialogue {
        dialogue.enabled = false;
    }
    doc
}

pub fn load_song_folder(folder_path: &Path) -> Result<ProjectDocument, FormatError> {
    let config_path = folder_path.join("config.json");
    let song_cfg: Option<SongConfig> = if fs::exists(&config_path) {
        let text = fs::read_to_string(&config_path)?;
        serde_json::from_str(&text).ok()
    } else {
        None
    };

    let chart_name = song_cfg
        .as_ref()
        .map(|c| c.chart_file.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("chart.beat");

    let mut chart_path = folder_path.join(chart_name);
    if !fs::exists(&chart_path) {
        for candidate in ["notes.beat", "chart.beat", "notes.chart", "song.chart"] {
            let path = folder_path.join(candidate);
            if fs::is_file(&path) {
                chart_path = path;
                break;
            }
        }
    }
    if !fs::exists(&chart_path) {
        return Err(FormatError::ChartNotFound(
            chart_path.to_string_lossy().to_string(),
        ));
    }

    if chart_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("chart"))
    {
        return crate::chart_format::load_chart_file(&chart_path);
    }
    let chart_text = fs::read_to_string(&chart_path)?;
    let beat_file: BeatFile = serde_json::from_str(&chart_text)?;

    let mut doc = convert_beat_file_to_document(beat_file, song_cfg);
    doc.source_folder = Some(folder_path.to_path_buf());

    // Check for cover image in folder
    for ext in &["jpg", "jpeg", "png"] {
        let cover_p = folder_path.join(format!("cover.{ext}"));
        if fs::exists(&cover_p) {
            doc.cover_file = Some(format!("cover.{ext}"));
            break;
        }
    }

    Ok(doc)
}
