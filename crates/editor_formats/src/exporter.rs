use crate::beat_format::*;
use crate::importer::FormatError;
use crate::song_config::SongConfig;
use editor_core::document::*;
use std::collections::HashSet;
use editor_platform::fs;
use std::path::{Path, PathBuf};

pub fn convert_document_to_beat_file(doc: &ProjectDocument) -> BeatFile {
    let mut beat = BeatFile {
        config: BeatConfigData {
            title: doc.title.clone(),
            artist: doc.artist.clone(),
            audio_file: doc.audio_file.clone(),
            background_file: Some(doc.background_file.clone()),
            font_file: Some(doc.font_file.clone()),
            // Export the resolved state explicitly so an adjacent old
            // config.json cannot resurrect a previously removed layout.
            ui_layout: Some(doc.ui_layout.clone().unwrap_or_default()),
            theme_color: doc.theme_color.clone(),
            elements_color: doc.elements_color.clone(),
        },
        metadata: BeatMetadataData {
            resolution: doc.resolution,
            offset: doc.offset,
        },
        bpm_changes: doc
            .bpm_changes
            .iter()
            .map(|b| BeatBpmData {
                tick: b.tick,
                bpm: b.bpm,
            })
            .collect(),
        events: doc
            .events
            .iter()
            .map(|e| BeatEventData {
                tick: e.tick,
                event_name: e.event_name.clone(),
            })
            .collect(),
        tracks: doc
            .tracks
            .iter()
            .map(|t| BeatTrackData {
                name: t.name.clone(),
                notes: t
                    .notes
                    .iter()
                    .map(|n| BeatNoteData {
                        tick: n.tick,
                        lane: n.lane,
                        length: n.length,
                    })
                    .collect(),
            })
            .collect(),
        lyrics: doc
            .lyrics
            .main
            .iter()
            .map(|l| BeatLyricLineData {
                time: l.time,
                text: l.text.clone(),
                words: l
                    .words
                    .iter()
                    .map(|w| BeatLyricWordData {
                        time: w.time,
                        duration: w.duration,
                        text: w.text.clone(),
                        anim: w.anim.clone(),
                        position: w.position,
                        scale: w.scale,
                    })
                    .collect(),
                anim: l.anim.clone(),
            })
            .collect(),
        disable_lyric_pop: doc.lyrics.disable_default_pop,
        sans_dialogue: doc.sans_dialogue().cloned(),
        unknown_fields: doc.unknown_fields.clone(),
    };

    // Sort bpmChanges and events by tick
    let mut editorial = beat
        .unknown_fields
        .get("editorData")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    editorial.insert(
        "timeSignatures".into(),
        serde_json::to_value(&doc.time_signatures).unwrap(),
    );
    editorial.insert(
        "songMetadata".into(),
        serde_json::to_value(&doc.song_metadata).unwrap(),
    );
    editorial.insert("lyrics".into(), serde_json::to_value(&doc.lyrics).unwrap());
    editorial.insert(
        "coverFile".into(),
        serde_json::to_value(&doc.cover_file).unwrap(),
    );
    let star_power: std::collections::BTreeMap<_, _> = doc
        .tracks
        .iter()
        .filter(|t| !t.star_power_phrases.is_empty())
        .map(|t| (t.name.clone(), t.star_power_phrases.clone()))
        .collect();
    editorial.insert(
        "starPower".into(),
        serde_json::to_value(star_power).unwrap(),
    );
    // An array also preserves phrases when an imported file has repeated track
    // names; keep the older name lookup for compatibility with prior exports.
    editorial.insert(
        "starPowerByTrack".into(),
        serde_json::to_value(
            doc.tracks
                .iter()
                .map(|track| &track.star_power_phrases)
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    );
    beat.unknown_fields
        .insert("editorData".into(), serde_json::Value::Object(editorial));
    beat.bpm_changes.sort_by_key(|b| b.tick);
    beat.events.sort_by_key(|e| e.tick);
    for t in &mut beat.tracks {
        t.notes.sort_by_key(|n| n.tick);
    }
    beat.lyrics.sort_by(|a, b| a.time.total_cmp(&b.time));

    beat
}

pub fn export_song_folder(
    doc: &ProjectDocument,
    out_dir: &Path,
    copy_media: bool,
) -> Result<(), FormatError> {
    validate_ui_layout(doc)?;
    let mut exported = doc.clone();
    let background = background_media(doc)?
        .map(|(source, name)| {
            background_name_without_media_conflict(doc, &source, name, out_dir, None)
                .map(|name| (source, name))
        })
        .transpose()?;
    let font = font_media(doc)?
        .map(|(source, name)| {
            font_name_without_media_conflict(doc, &source, name, out_dir, None)
                .map(|name| (source, name))
        })
        .transpose()?;
    if let Some((_, name)) = &background {
        exported.background_file = name.clone();
    }
    if let Some((_, name)) = &font {
        exported.font_file = name.clone();
    }
    if !fs::exists(&out_dir) {
        fs::create_dir_all(out_dir)?;
    }
    if let Some((source, name)) = background {
        copy_background(&source, &out_dir.join(name))?;
    }
    if let Some((source, name)) = font {
        copy_font(&source, &out_dir.join(name))?;
    }
    copy_sans_voice(doc, &mut exported, &out_dir.join("chart.beat"))?;

    // 1. Export chart.beat
    let beat_file = convert_document_to_beat_file(&exported);
    let beat_json = serde_json::to_string_pretty(&beat_file)?;
    let chart_path = out_dir.join("chart.beat");
    fs::write(chart_path, beat_json)?;

    // 2. Export config.json, preserving any existing custom/extra fields (e.g., contentRating, year, album)
    let config_path = out_dir.join("config.json");
    let existing_cfg: Option<SongConfig> = if fs::is_file(&config_path) {
        fs::read_to_string(&config_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    } else if let Some(ref src) = doc.source_folder {
        let src_config = src.join("config.json");
        if fs::is_file(&src_config) {
            fs::read_to_string(&src_config)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
        } else {
            None
        }
    } else {
        None
    };
    let config = SongConfig {
        title: doc.title.clone(),
        artist: doc.artist.clone(),
        offset: doc.offset,
        chart_file: "chart.beat".to_string(),
        audio_file: doc.audio_file.clone(),
        background_file: exported.background_file,
        font_file: exported.font_file,
        ui_layout: Some(doc.ui_layout.clone().unwrap_or_default()),
        lyrics_file: existing_cfg
            .as_ref()
            .map(|c| c.lyrics_file.clone())
            .unwrap_or_default(),
        theme_color: doc.theme_color.clone(),
        elements_color: doc.elements_color.clone(),
        extra: existing_cfg.map(|c| c.extra).unwrap_or_default(),
    };
    let config_json = serde_json::to_string_pretty(&config)?;
    fs::write(config_path, config_json)?;

    // 3. Copy audio, cover and stems if requested and available from source_folder
    if copy_media {
        let copy_if_needed = |src_path: &Path, dest_path: &Path| -> Result<(), FormatError> {
            if !fs::exists(&src_path) {
                return Ok(());
            }
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent)?;
            }
            if fs::exists(&dest_path) {
                if let (Ok(s), Ok(d)) = (fs::canonicalize(&src_path), fs::canonicalize(&dest_path)) {
                    if s == d {
                        return Ok(());
                    }
                }
            }
            fs::copy(src_path, dest_path).map_err(|e| {
                FormatError::Invalid(format!("Error al copiar medio {}: {e}", src_path.display()))
            })?;
            Ok(())
        };

        if let Some(ref src) = doc.source_folder {
            if src != out_dir {
                let src_audio = src.join(&doc.audio_file);
                let dest_audio = out_dir.join(&doc.audio_file);
                copy_if_needed(&src_audio, &dest_audio)?;

                if let Some(ref cover) = doc.cover_file {
                    let src_cover = src.join(cover);
                    let dest_cover = out_dir.join(cover);
                    copy_if_needed(&src_cover, &dest_cover)?;
                }

                for stem in &doc.audio_stems {
                    let src_stem = if editor_platform::is_absolute(&stem.path) {
                        stem.path.clone()
                    } else {
                        src.join(&stem.path)
                    };
                    if let Some(name) = stem.path.file_name() {
                        let dest_stem = out_dir.join(name);
                        copy_if_needed(&src_stem, &dest_stem)?;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Export a playable .beat together with its configured background and font.
/// Only the exported copy receives portable media names.
pub fn export_beat_file(doc: &ProjectDocument, path: &Path) -> Result<(), FormatError> {
    validate_ui_layout(doc)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let background = background_media(doc)?
        .map(|(source, name)| {
            background_name_without_media_conflict(doc, &source, name, parent, path.file_name())
                .map(|name| (source, name))
        })
        .transpose()?;
    let mut exported = doc.clone();
    let font = font_media(doc)?
        .map(|(source, name)| {
            font_name_without_media_conflict(doc, &source, name, parent, path.file_name())
                .map(|name| (source, name))
        })
        .transpose()?;
    if let Some((source, _)) = &font {
        if fs::exists(&path) && fs::canonicalize(&path)? == *source {
            return Err(FormatError::Invalid(
                "El archivo .beat no puede reemplazar la fuente del nivel".into(),
            ));
        }
    }
    if let Some((source, name)) = background {
        if fs::exists(&path) && fs::canonicalize(&path)? == source {
            return Err(FormatError::Invalid(
                "El archivo .beat no puede reemplazar la imagen de fondo".into(),
            ));
        }
        exported.background_file = name.clone();
        fs::create_dir_all(parent)?;
        copy_background(&source, &parent.join(name))?;
    }
    if let Some((source, name)) = font {
        exported.font_file = name.clone();
        fs::create_dir_all(parent)?;
        copy_font(&source, &parent.join(name))?;
    }
    copy_sans_voice(doc, &mut exported, path)?;
    let json = serde_json::to_string_pretty(&convert_document_to_beat_file(&exported))?;
    fs::write(path, json)?;
    Ok(())
}

pub(crate) fn validate_ui_layout(doc: &ProjectDocument) -> Result<(), FormatError> {
    if let Some(layout) = &doc.ui_layout {
        layout.validate().map_err(FormatError::Invalid)?;
    }
    Ok(())
}

pub(crate) fn sans_voice_media(doc: &ProjectDocument) -> Result<Option<(PathBuf, String)>, FormatError> {
    let Some(path) = doc.sans_voice_path() else { return Ok(None); };
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !fs::is_file(&path) || !matches!(extension.as_str(), "wav" | "ogg" | "mp3") {
        return Err(FormatError::Invalid(format!("No se puede usar la voz de Sans: {}", path.display())));
    }
    Ok(Some((fs::canonicalize(&path)?, extension)))
}

pub(crate) fn sans_voice_name(extension: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    (0..).map(|index| {
        if index == 0 { format!("sans-voice.{extension}") }
        else { format!("sans-voice-{index}.{extension}") }
    }).find(|name| !taken(name)).unwrap()
}

pub(crate) fn copy_sans_voice(doc: &ProjectDocument, exported: &mut ProjectDocument, chart: &Path) -> Result<(), FormatError> {
    let Some((source, extension)) = sans_voice_media(doc)? else { return Ok(()); };
    let parent = chart.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let reserved = [
        Some(Path::new(&doc.audio_file)), doc.cover_file.as_deref().map(Path::new),
        Some(Path::new(&doc.background_file)), Some(Path::new(&doc.font_file)), Some(chart),
    ].into_iter().flatten().chain(doc.audio_stems.iter().map(|stem| stem.path.as_path()));
    let reserved: HashSet<_> = reserved.filter_map(|path| path.file_name()).map(|name| name.to_string_lossy().to_lowercase()).collect();
    let bytes = fs::read(&source)?;
    let name = sans_voice_name(&extension, |name| {
        let destination = parent.join(name);
        reserved.contains(name) || (fs::exists(&destination) && !fs::read(destination).is_ok_and(|data| data == bytes))
    });
    let destination = parent.join(&name);
    if !fs::exists(&destination) {
        use std::io::Write;
        fs::create_dir_all(parent)?;
        fs::OpenOptions::new().write(true).create_new(true).open(&destination)?.write_all(&bytes)?;
    }
    if let Some(dialogue) = &mut exported.lyrics.sans_dialogue { dialogue.voice_file = name; }
    Ok(())
}

/// Resolve and validate before creating any export files. Canonical paths also
/// let folder and ZIP exports recognize an image already present as media.
pub(crate) fn background_media(
    doc: &ProjectDocument,
) -> Result<Option<(PathBuf, String)>, FormatError> {
    if doc.background_file.is_empty() {
        return Ok(None);
    }
    let source = doc.background_path().ok_or_else(|| {
        FormatError::Invalid(format!(
            "No se puede resolver la imagen de fondo: {}",
            doc.background_file
        ))
    })?;
    let extension = background_image_extension(&source).ok_or_else(|| {
        FormatError::Invalid("La imagen de fondo debe ser PNG, JPG, JPEG o GIF".into())
    })?;
    let resolved = fs::canonicalize(&source).map_err(|error| {
        FormatError::Invalid(format!(
            "No se puede abrir la imagen de fondo {}: {error}",
            source.display()
        ))
    })?;
    if !fs::is_file(&resolved) {
        return Err(FormatError::Invalid(format!(
            "La imagen de fondo no es un archivo: {}",
            source.display()
        )));
    }
    Ok(Some((resolved, format!("background.{extension}"))))
}

pub(crate) fn font_media(doc: &ProjectDocument) -> Result<Option<(PathBuf, String)>, FormatError> {
    if doc.font_file.is_empty() {
        return Ok(None);
    }
    let source = doc.font_path().ok_or_else(|| {
        FormatError::Invalid(format!("No se puede resolver la fuente: {}", doc.font_file))
    })?;
    editor_core::fonts::validate_font_file(&source).map_err(|error| {
        FormatError::Invalid(format!("La fuente del nivel no es válida: {error}"))
    })?;
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let resolved = fs::canonicalize(&source).map_err(|error| {
        FormatError::Invalid(format!(
            "No se puede abrir la fuente {}: {error}",
            source.display()
        ))
    })?;
    Ok(Some((resolved, format!("custom-font.{extension}"))))
}

fn font_name_without_media_conflict(
    doc: &ProjectDocument,
    source: &Path,
    mut name: String,
    out_dir: &Path,
    output_file: Option<&std::ffi::OsStr>,
) -> Result<String, FormatError> {
    let mut occupied: HashSet<String> = [
        doc.audio_file.as_str(),
        doc.cover_file.as_deref().unwrap_or(""),
        doc.background_file.as_str(),
        "chart.beat",
        "notes.beat",
        "notes.chart",
        "config.json",
        "song.ini",
    ]
    .into_iter()
    .map(|name| name.to_lowercase())
    .collect();
    occupied.extend(doc.audio_stems.iter().filter_map(|stem| {
        stem.path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    }));
    if let Some(output_file) = output_file {
        occupied.insert(output_file.to_string_lossy().to_lowercase());
    }
    if fs::exists(&out_dir) {
        let font_bytes = fs::read(source)?;
        for item in fs::read_dir(out_dir)? {
            let item = item?;
            // In-place exports may already use this exact font. Other existing
            // files (including lyrics and unrelated media) remain untouched.
            let existing_name = item.file_name().to_string_lossy().to_lowercase();
            let identical_export = existing_name.starts_with("custom-font")
                && item.metadata()?.len() == font_bytes.len() as u64
                && fs::read(item.path()).is_ok_and(|bytes| bytes == font_bytes);
            if fs::canonicalize(item.path()).ok().as_deref() != Some(source) && !identical_export {
                occupied.insert(existing_name);
            }
        }
    }
    let extension = Path::new(&name)
        .extension()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let mut suffix = 1;
    while occupied.contains(&name.to_lowercase()) {
        name = format!("custom-font-{suffix}.{extension}");
        suffix += 1;
    }
    Ok(name)
}

fn copy_font(source: &Path, destination: &Path) -> Result<(), FormatError> {
    if fs::exists(&destination) && source == fs::canonicalize(&destination)? {
        return Ok(());
    }
    fs::copy(source, destination).map_err(|error| {
        FormatError::Invalid(format!(
            "No se pudo copiar la fuente a {}: {error}",
            destination.display()
        ))
    })?;
    Ok(())
}

fn copy_background(source: &Path, destination: &Path) -> Result<(), FormatError> {
    if fs::exists(&destination) && source == fs::canonicalize(&destination)? {
        return Ok(());
    }
    fs::copy(source, destination).map_err(|error| {
        FormatError::Invalid(format!(
            "No se pudo copiar la imagen de fondo a {}: {error}",
            destination.display()
        ))
    })?;
    Ok(())
}

fn background_name_without_media_conflict(
    doc: &ProjectDocument,
    source: &Path,
    mut name: String,
    out_dir: &Path,
    output_file: Option<&std::ffi::OsStr>,
) -> Result<String, FormatError> {
    let mut occupied: HashSet<String> = [
        doc.audio_file.as_str(),
        doc.cover_file.as_deref().unwrap_or(""),
        doc.font_file.as_str(),
        "chart.beat",
        "notes.beat",
        "notes.chart",
        "config.json",
        "song.ini",
    ]
    .into_iter()
    .map(|name| name.to_lowercase())
    .collect();
    occupied.extend(doc.audio_stems.iter().filter_map(|stem| {
        stem.path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    }));
    if let Some(output_file) = output_file {
        occupied.insert(output_file.to_string_lossy().to_lowercase());
    }
    if fs::exists(&out_dir) {
        let bg_bytes = fs::read(source)?;
        for item in fs::read_dir(out_dir)? {
            let item = item?;
            let existing_name = item.file_name().to_string_lossy().to_lowercase();
            let identical_export = existing_name.starts_with("background")
                && item.metadata()?.len() == bg_bytes.len() as u64
                && fs::read(item.path()).is_ok_and(|bytes| bytes == bg_bytes);
            if fs::canonicalize(item.path()).ok().as_deref() != Some(source) && !identical_export {
                occupied.insert(existing_name);
            }
        }
    }
    let extension = Path::new(&name)
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut suffix = 1;
    while occupied.contains(&name.to_lowercase()) {
        name = format!("background-{suffix}.{extension}");
        suffix += 1;
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importer::convert_beat_file_to_document;

    fn rich_document() -> ProjectDocument {
        let mut doc = ProjectDocument {
            title: "Canción \"especial\" 日本語".into(),
            artist: "José".into(),
            cover_file: Some("portada única.png".into()),
            background_file: "fondo único.png".into(),
            font_file: "fuente única.otf".into(),
            bpm_changes: vec![
                BpmChange {
                    tick: 0,
                    bpm: 120.001,
                },
                BpmChange {
                    tick: 384,
                    bpm: 150.501,
                },
            ],
            time_signatures: vec![
                TimeSignatureChange {
                    tick: 0,
                    numerator: 3,
                    denominator_power: 2,
                },
                TimeSignatureChange {
                    tick: 576,
                    numerator: 6,
                    denominator_power: 3,
                },
            ],
            ..Default::default()
        };
        doc.song_metadata.album = "Álbum".into();
        doc.song_metadata.charter = "Mapper 日本".into();
        doc.song_metadata.preview_start = 3.125;
        doc.song_metadata
            .custom_properties
            .insert("customOrigin".into(), "Web ➜ Rust".into());
        doc.tracks[0].notes.push(Note::new_hold(192, 7, 96));
        doc.tracks[0].star_power_phrases.push(StarPowerPhrase {
            id: uuid::Uuid::new_v4(),
            tick: 192,
            length: 384,
        });
        // Importing arrays can produce repeated names; phrases must not merge.
        let mut second = Track::new(&doc.tracks[0].name);
        second.star_power_phrases.push(StarPowerPhrase {
            id: uuid::Uuid::new_v4(),
            tick: 768,
            length: 192,
        });
        doc.tracks.push(second);
        doc.lyrics.main = vec![LyricsLine { anim: None,
            time: 1.125,
            text: "Hola \"mundo\"".into(),
            words: vec![
                LyricsWord::new(1.125, 0.375, "Hola"),
                LyricsWord::new(1.5, 0.25, "\"mundo\""),
            ],
        }];
        doc.lyrics.translation = Some(vec![LyricsLine::new(1.125, "Hello world")]);
        doc.lyrics.romanization = Some(vec![LyricsLine::new(1.125, "Konnichiwa")]);
        doc.unknown_fields.insert(
            "foreignData".into(),
            serde_json::json!({"保留": [1, "á", true]}),
        );
        doc.unknown_fields.insert(
            "editorData".into(),
            serde_json::json!({"vendorExtension": {"keep": "原文"}}),
        );
        doc
    }

    #[test]
    fn beat_round_trip_preserves_editorial_data_lyrics_and_unknown_extensions() {
        let doc = rich_document();
        let json = serde_json::to_string_pretty(&convert_document_to_beat_file(&doc)).unwrap();
        let loaded = convert_beat_file_to_document(serde_json::from_str(&json).unwrap(), None);
        assert_eq!(loaded.title, doc.title);
        assert_eq!(loaded.cover_file, doc.cover_file);
        assert_eq!(loaded.background_file, doc.background_file);
        assert_eq!(loaded.font_file, doc.font_file);
        assert_eq!(loaded.time_signatures, doc.time_signatures);
        assert_eq!(loaded.bpm_changes, doc.bpm_changes);
        assert_eq!(loaded.song_metadata, doc.song_metadata);
        assert_eq!(loaded.lyrics, doc.lyrics);
        assert_eq!(loaded.tracks[0].notes[0].lane, 7);
        assert_eq!(loaded.tracks[0].notes[0].length, 96);
        for (expected, track) in doc.tracks.iter().zip(&loaded.tracks) {
            assert_eq!(track.star_power_phrases, expected.star_power_phrases);
        }
        assert_eq!(
            loaded.unknown_fields["foreignData"],
            doc.unknown_fields["foreignData"]
        );
        assert_eq!(
            loaded.unknown_fields["editorData"]["vendorExtension"],
            doc.unknown_fields["editorData"]["vendorExtension"]
        );
    }

    #[test]
    fn beatproj_round_trip_preserves_the_complete_document_and_ids() {
        let dir = std::env::temp_dir().join(format!("beat-project-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fixture.beatproj");
        let doc = rich_document();
        crate::project_format::save_project_file(&doc, &path).unwrap();
        let mut loaded = crate::project_format::load_project_file(&path).unwrap();
        assert_eq!(loaded.source_folder.as_deref(), Some(dir.as_path()));
        loaded.source_folder = doc.source_folder.clone();
        assert_eq!(loaded, doc);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_export_preserves_extra_config_fields() {
        let dir = std::env::temp_dir().join(format!("beat-extra-cfg-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let initial_config = serde_json::json!({
            "title": "Test",
            "artist": "Old Artist",
            "album": "Test Album",
            "genre": "Electronic",
            "year": 2025,
            "contentRating": 2,
            "lyricsFile": "lyrics.lrc",
            "themeColor": "#00d2ff",
            "elementsColor": "#ffffff"
        });
        fs::write(
            dir.join("config.json"),
            serde_json::to_string_pretty(&initial_config).unwrap(),
        )
        .unwrap();
        let doc = ProjectDocument {
            title: "Updated Title".into(),
            artist: "Updated Artist".into(),
            source_folder: Some(dir.clone()),
            ..Default::default()
        };
        export_song_folder(&doc, &dir, false).unwrap();
        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
        assert_eq!(raw["title"], "Updated Title");
        assert_eq!(raw["artist"], "Updated Artist");
        assert_eq!(raw["contentRating"], 2);
        assert_eq!(raw["year"], 2025);
        assert_eq!(raw["album"], "Test Album");
        assert_eq!(raw["genre"], "Electronic");
        assert_eq!(raw["lyricsFile"], "lyrics.lrc");
        fs::remove_dir_all(dir).unwrap();
    }
}
