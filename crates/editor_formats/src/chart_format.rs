//! Native reader/writer for the text .chart interchange format.
use crate::importer::FormatError;
use editor_core::document::*;
use editor_timing::converter::TimingEngine;
use std::fmt::Write;
use std::path::Path;
use uuid::Uuid;

fn unquote(value: &str) -> String {
    serde_json::from_str::<String>(value.trim())
        .unwrap_or_else(|_| value.trim().trim_matches('"').to_owned())
}

fn without_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in line.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            b'/' if !in_string && line.as_bytes().get(index + 1) == Some(&b'/') => {
                return &line[..index]
            }
            _ => {}
        }
    }
    line
}

pub fn parse_chart(text: &str) -> Result<ProjectDocument, FormatError> {
    let mut doc = ProjectDocument::default();
    doc.tracks.clear();
    doc.events.clear();
    doc.bpm_changes.clear();
    doc.time_signatures.clear();
    let mut section = String::new();
    let mut recognized = false;
    let mut native_lyrics: Option<Vec<LyricsLine>> = None;
    for (line_index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = without_comment(raw).trim();
        if line.is_empty() || line.starts_with("//") || line == "{" || line == "}" {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_owned();
            recognized = true;
            if !matches!(section.as_str(), "Song" | "SyncTrack" | "Events")
                && !doc.tracks.iter().any(|t| t.name == section)
            {
                doc.tracks.push(Track::new(&section));
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if section == "Song" {
            let value = unquote(value);
            match key.to_ascii_lowercase().as_str() {
                "name" => doc.title = value,
                "artist" => doc.artist = value,
                "musicstream" => doc.audio_file = value,
                "resolution" => {
                    doc.resolution = value.parse::<u32>().ok().filter(|v| *v > 0).unwrap_or(192)
                }
                "offset" => {
                    doc.offset = value
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0)
                }
                "album" => doc.song_metadata.album = value,
                "genre" => doc.song_metadata.genre = value,
                "year" => doc.song_metadata.year = value,
                "charter" => doc.song_metadata.charter = value,
                "player2" => doc.song_metadata.player2 = value,
                "mediatype" => doc.song_metadata.media_type = value,
                "difficulty" => doc.song_metadata.difficulty = value.parse().unwrap_or(0),
                "previewstart" => doc.song_metadata.preview_start = value.parse().unwrap_or(0.0),
                "previewend" => doc.song_metadata.preview_end = value.parse().unwrap_or(0.0),
                "themecolor" => doc.theme_color = value,
                "elementscolor" => doc.elements_color = value,
                "backgroundfile" => doc.background_file = value,
                "fontfile" => doc.font_file = value,
                "disablelyricpop" => doc.lyrics.disable_default_pop = value.eq_ignore_ascii_case("true"),
                "sansdialogue" => {
                    doc.lyrics.sans_dialogue = serde_json::from_str(&value)
                        .map_err(|error| FormatError::Invalid(format!("Diálogo de Sans inválido: {error}")))?;
                }
                "lyricsdata" => {
                    let data: serde_json::Value = serde_json::from_str(&value).map_err(|error| FormatError::Invalid(format!("LyricsData inválido: {error}")))?;
                    native_lyrics = Some(serde_json::from_value(data.get("lyrics").cloned().unwrap_or(serde_json::json!([])))
                        .map_err(|error| FormatError::Invalid(format!("Letras inválidas: {error}")))?);
                }
                "uilayout" => {
                    doc.ui_layout = serde_json::from_str(&value).map_err(|error| {
                        FormatError::Invalid(format!(
                            "Diseño de UI inválido en línea {}: {error}", line_index + 1
                        ))
                    })?;
                }
                _ => {
                    doc.song_metadata
                        .custom_properties
                        .insert(key.to_owned(), value);
                }
            }
            continue;
        }
        let tick: i64 = key.parse().map_err(|_| {
            FormatError::Invalid(format!("Tick inválido en línea {}", line_index + 1))
        })?;
        if tick < 0 {
            return Err(FormatError::Invalid(format!(
                "Tick negativo en línea {}",
                line_index + 1
            )));
        }
        let tokens: Vec<&str> = value.split_whitespace().collect();
        if value.starts_with("E ") {
            doc.events.push(ChartEvent::new(tick, unquote(&value[2..])));
        } else if section == "SyncTrack" {
            match tokens.as_slice() {
                ["B", bpm, ..] => {
                    let bpm = (bpm.parse::<f64>().unwrap_or(0.0) / 1000.0) as f32;
                    if !bpm.is_finite() || bpm < 0.1 {
                        return Err(FormatError::Invalid(format!(
                            "BPM inválido en línea {}",
                            line_index + 1
                        )));
                    }
                    doc.bpm_changes.push(BpmChange { tick, bpm });
                }
                ["TS", numerator, rest @ ..] => {
                    let numerator = numerator.parse::<u32>().unwrap_or(0);
                    let denominator_power = rest
                        .first()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(2);
                    if numerator == 0 || numerator > 64 || denominator_power > 6 {
                        return Err(FormatError::Invalid("Compás inválido".into()));
                    }
                    doc.time_signatures.push(TimeSignatureChange {
                        tick,
                        numerator,
                        denominator_power,
                    });
                }
                _ => {}
            }
        } else if let Some(track) = doc.tracks.iter_mut().find(|track| track.name == section) {
            match tokens.as_slice() {
                ["N", lane, length, ..] => {
                    let lane = lane
                        .parse::<u32>()
                        .map_err(|_| FormatError::Invalid("Carril inválido".into()))?;
                    let length = length
                        .parse::<i64>()
                        .map_err(|_| FormatError::Invalid("Duración inválida".into()))?;
                    track.notes.push(Note {
                        id: Uuid::new_v4(),
                        tick,
                        lane,
                        length: length.max(0),
                    });
                }
                ["S", "2", length, ..] => track.star_power_phrases.push(StarPowerPhrase {
                    id: Uuid::new_v4(),
                    tick,
                    length: length.parse::<i64>().unwrap_or(0).max(0),
                }),
                _ => {}
            }
        }
    }
    if !recognized {
        return Err(FormatError::Invalid(
            "El archivo no contiene secciones .chart".into(),
        ));
    }
    doc.bpm_changes.sort_by_key(|b| b.tick);
    if doc.bpm_changes.first().is_none_or(|b| b.tick != 0) {
        doc.bpm_changes.insert(
            0,
            BpmChange {
                tick: 0,
                bpm: 120.0,
            },
        );
    }
    doc.time_signatures.sort_by_key(|ts| ts.tick);
    if doc.time_signatures.first().is_none_or(|ts| ts.tick != 0) {
        doc.time_signatures
            .insert(0, default_time_signatures().remove(0));
    }
    for track in &mut doc.tracks {
        track.notes.sort_by_key(|n| (n.tick, n.lane));
    }
    if doc.tracks.is_empty() {
        doc.tracks.push(Track::new("ExpertKeyboard"));
    }
    doc.events.sort_by_key(|event| event.tick);
    chart_events_to_lyrics(&mut doc);
    if let Some(lyrics) = native_lyrics { doc.lyrics.main = lyrics; }
    Ok(doc)
}

fn chart_events_to_lyrics(doc: &mut ProjectDocument) {
    let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
    doc.lyrics.main = lyrics_from_events(&doc.events, &timing);
}

fn lyrics_from_events(events: &[ChartEvent], timing: &TimingEngine) -> Vec<LyricsLine> {
    let mut lines = Vec::new();
    let mut current: Option<LyricsLine> = None;
    for event in events {
        let time = timing.tick_to_seconds(event.tick);
        if event.event_name == "phrase_start" {
            if let Some(line) = current.take() {
                if !line.words.is_empty() {
                    lines.push(line);
                }
            }
            current = Some(LyricsLine::new(time, ""));
        } else if let Some(word) = event.event_name.strip_prefix("lyric ") {
            let line = current.get_or_insert_with(|| LyricsLine::new(time, ""));
            if let Some(previous) = line.words.last_mut() {
                previous.duration = (time - previous.time).max(0.01);
            }
            if !line.text.is_empty() {
                line.text.push(' ');
            }
            line.text.push_str(word);
            line.words.push(LyricsWord { anim: None,
                time,
                duration: 0.25,
                text: word.into(),
            });
        } else if event.event_name == "phrase_end" {
            if let Some(mut line) = current.take() {
                if let Some(word) = line.words.last_mut() {
                    word.duration = (time - word.time).max(0.01);
                }
                if !line.words.is_empty() {
                    lines.push(line);
                }
            }
        }
    }
    if let Some(line) = current {
        if !line.words.is_empty() {
            lines.push(line);
        }
    }
    lines
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

pub fn serialize_chart(doc: &ProjectDocument) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "[Song]\n{{");
    for (key, value) in [
        ("Name", &doc.title),
        ("Artist", &doc.artist),
        ("MusicStream", &doc.audio_file),
        ("Album", &doc.song_metadata.album),
        ("Genre", &doc.song_metadata.genre),
        ("Year", &doc.song_metadata.year),
        ("Charter", &doc.song_metadata.charter),
        ("Player2", &doc.song_metadata.player2),
        ("MediaType", &doc.song_metadata.media_type),
        ("ThemeColor", &doc.theme_color),
        ("ElementsColor", &doc.elements_color),
        ("BackgroundFile", &doc.background_file),
        ("FontFile", &doc.font_file),
    ] {
        let _ = writeln!(out, "  {key} = {}", quoted(value));
    }
    let layout = doc.ui_layout.clone().unwrap_or_default();
    let _ = writeln!(out, "  UILayout = {}", serde_json::to_string(&layout).unwrap());
    if doc.lyrics.disable_default_pop {
        let _ = writeln!(out, "  DisableLyricPop = true");
    }
    if let Some(dialogue) = doc.sans_dialogue() {
        let _ = writeln!(out, "  SansDialogue = {}", serde_json::to_string(dialogue).unwrap());
    }
    if !doc.lyrics.main.is_empty() {
        let _ = writeln!(out, "  LyricsData = {}", serde_json::json!({"lyrics": doc.lyrics.main}));
    }
    let _=writeln!(out,"  Resolution = {}\n  Offset = {}\n  Difficulty = {}\n  PreviewStart = {}\n  PreviewEnd = {}",doc.resolution,doc.offset,doc.song_metadata.difficulty,doc.song_metadata.preview_start,doc.song_metadata.preview_end);
    for (key, value) in &doc.song_metadata.custom_properties {
        if !key.contains(['\n', '\r', '=', '[', ']'])
            && !key.eq_ignore_ascii_case("BackgroundFile")
            && !key.eq_ignore_ascii_case("FontFile")
            && !key.eq_ignore_ascii_case("UILayout")
            && !key.eq_ignore_ascii_case("LyricsData")
            && !key.eq_ignore_ascii_case("DisableLyricPop")
            && !key.eq_ignore_ascii_case("SansDialogue")
        {
            let _ = writeln!(out, "  {key} = {}", quoted(value));
        }
    }
    let _ = writeln!(out, "}}\n[SyncTrack]\n{{");
    let mut sync = Vec::new();
    for b in &doc.bpm_changes {
        sync.push((
            b.tick,
            format!("B {}", (b.bpm as f64 * 1000.0).round() as i64),
        ));
    }
    for ts in &doc.time_signatures {
        sync.push((
            ts.tick,
            format!("TS {} {}", ts.numerator, ts.denominator_power),
        ));
    }
    sync.sort_by_key(|(tick, _)| *tick);
    for (tick, value) in sync {
        let _ = writeln!(out, "  {tick} = {value}");
    }
    let _ = writeln!(out, "}}\n[Events]\n{{");
    let timing = TimingEngine::new(doc.resolution, doc.offset, &doc.bpm_changes);
    // Keep the original ticks and phrase markers on an untouched import. Once
    // lyrics are edited, derive the interchange events from the edited words.
    let preserve_vocals =
        doc.lyrics.main.is_empty() || doc.lyrics.main == lyrics_from_events(&doc.events, &timing);
    let mut events: Vec<(i64, String)> = doc
        .events
        .iter()
        .filter(|e| {
            preserve_vocals
                || !(e.event_name == "phrase_start"
                    || e.event_name == "phrase_end"
                    || e.event_name.starts_with("lyric "))
        })
        .map(|e| (e.tick, e.event_name.clone()))
        .collect();
    for line in doc.lyrics.main.iter().filter(|_| !preserve_vocals) {
        events.push((timing.seconds_to_tick(line.time), "phrase_start".into()));
        if line.words.is_empty() {
            events.push((
                timing.seconds_to_tick(line.time),
                format!("lyric {}", line.text),
            ));
        }
        for word in &line.words {
            events.push((
                timing.seconds_to_tick(word.time),
                format!("lyric {}", word.text),
            ));
        }
        let end = line
            .words
            .last()
            .map(|w| w.time + w.duration)
            .unwrap_or(line.time + 1.0);
        events.push((timing.seconds_to_tick(end), "phrase_end".into()));
    }
    events.sort_by_key(|(tick, _)| *tick);
    for (tick, value) in events {
        let _ = writeln!(out, "  {tick} = E {}", quoted(&value));
    }
    let _ = writeln!(out, "}}");
    for track in &doc.tracks {
        let _ = writeln!(
            out,
            "[{}]\n{{",
            track.name.replace(['[', ']', '\n', '\r'], "")
        );
        let mut entries: Vec<(i64, u32, String)> = track
            .notes
            .iter()
            .map(|n| {
                (
                    n.tick,
                    n.lane.saturating_add(1),
                    format!("N {} {}", n.lane, n.length),
                )
            })
            .collect();
        entries.extend(
            track
                .star_power_phrases
                .iter()
                .map(|sp| (sp.tick, 0, format!("S 2 {}", sp.length))),
        );
        entries.sort_by_key(|(tick, lane, _)| (*tick, *lane));
        for (tick, _, value) in entries {
            let _ = writeln!(out, "  {tick} = {value}");
        }
        let _ = writeln!(out, "}}");
    }
    out
}

/// Write a chart only after checking custom UI values, preserving an existing
/// destination when the layout is not playable.
pub fn export_chart_file(doc: &ProjectDocument, path: &Path) -> Result<(), FormatError> {
    crate::exporter::validate_ui_layout(doc)?;
    let mut exported = doc.clone();
    crate::exporter::copy_sans_voice(doc, &mut exported, path)?;
    std::fs::write(path, serialize_chart(&exported))?;
    Ok(())
}

pub fn load_chart_file(path: &Path) -> Result<ProjectDocument, FormatError> {
    let text = std::fs::read_to_string(path)?;
    let config: Option<crate::song_config::SongConfig> = path
        .parent()
        .map(|parent| parent.join("config.json"))
        .filter(|config| config.is_file())
        .map(std::fs::read_to_string)
        .transpose()?
        .and_then(|text| serde_json::from_str(&text).ok());
    let mut doc = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("chart"))
    {
        let mut doc = parse_chart(&text)?;
        if let Some(config) = config {
            if !chart_has_song_field(&text, "BackgroundFile") {
                doc.background_file = config.background_file;
            }
            if !chart_has_song_field(&text, "FontFile") {
                doc.font_file = config.font_file;
            }
            if doc.ui_layout.is_none() {
                doc.ui_layout = config.ui_layout;
            }
        }
        doc
    } else {
        crate::importer::convert_beat_file_to_document(serde_json::from_str(&text)?, config)
    };
    doc.source_folder = path.parent().map(Path::to_path_buf);
    Ok(doc)
}

// The field's presence is meaningful: an explicit empty string removes a
// background, while legacy charts without the field inherit config.json.
fn chart_has_song_field(text: &str, field: &str) -> bool {
    let mut in_song = false;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = without_comment(raw).trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_song = line == "[Song]";
        } else if in_song
            && line
                .split_once('=')
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case(field))
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_chart_round_trip_preserves_timing_open_notes_phrases_and_quotes() {
        let input="[Song]\n{\n Name = \"Canción \\\"especial\\\"\"\n Resolution = 192\n Offset = -0.25\n Artist = \"José\"\n}\n[SyncTrack]\n{\n0 = B 120000\n384 = B 150500\n0 = TS 3\n576 = TS 6 3\n}\n[Events]\n{\n0 = E \"section Intro\"\n192 = E \"phrase_start\"\n192 = E \"lyric Hola\"\n384 = E \"phrase_end\"\n}\n[ExpertSingle]\n{\n192 = N 7 96\n192 = S 2 384\n}";
        let original = parse_chart(input).unwrap();
        let reread = parse_chart(&serialize_chart(&original)).unwrap();
        assert_eq!(original.title, reread.title);
        assert_eq!(original.bpm_changes, reread.bpm_changes);
        assert_eq!(original.time_signatures, reread.time_signatures);
        assert_eq!(reread.tracks[0].notes[0].lane, 7);
        assert_eq!(reread.tracks[0].star_power_phrases[0].length, 384);
        assert_eq!(reread.lyrics.main[0].words[0].text, "Hola");
        assert_eq!(reread.offset, -0.25);
    }

    #[test]
    fn millibpm_unicode_escaped_quotes_and_vocal_markers_survive_reexport() {
        let input = r###"[Song] // heading comment
{
Name = "Canción \"especial\" 日本語"
Artist = "José // en vivo"
MusicStream = "música.ogg"
Resolution = 192
Offset = 0.125
Source = "https://example.invalid/á"
}
[SyncTrack]
{
0 = B 120001 // thousandths of BPM
384 = B 150501
0 = TS 3 2
576 = TS 6 3
}
[Events]
{
0 = E "section Intro"
96 = E "phrase_start"
192 = E "lyric \"Hola\"-"
288 = E "lyric 世界"
384 = E "phrase_end"
480 = E "phrase_start"
480 = E "phrase_end"
}
[ExpertSingle]
{
192 = N 7 96
192 = S 2 384
}
"###;
        let original = parse_chart(input).unwrap();
        assert_eq!(original.bpm_changes[0].bpm, 120.001);
        assert_eq!(original.bpm_changes[1].bpm, 150.501);
        let serialized = serialize_chart(&original);
        assert!(serialized.contains("B 120001"));
        assert!(serialized.contains("B 150501"));
        let reread = parse_chart(&serialized).unwrap();
        assert_eq!(original.title, reread.title);
        assert_eq!(original.artist, "José // en vivo");
        assert_eq!(
            original.song_metadata.custom_properties,
            reread.song_metadata.custom_properties
        );
        assert_eq!(original.bpm_changes, reread.bpm_changes);
        assert_eq!(original.time_signatures, reread.time_signatures);
        let events = |doc: &ProjectDocument| {
            doc.events
                .iter()
                .map(|event| (event.tick, event.event_name.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(events(&original), events(&reread));
        assert_eq!(original.lyrics, reread.lyrics);
        assert_eq!(reread.tracks[0].notes[0].lane, 7);
        assert_eq!(reread.tracks[0].star_power_phrases[0].length, 384);

        let mut edited = original.clone();
        edited.lyrics.main[0].words[0].text = "Nuevo".into();
        let reread = parse_chart(&serialize_chart(&edited)).unwrap();
        assert_eq!(reread.lyrics.main[0].words[0].text, "Nuevo");
        assert!(!reread
            .events
            .iter()
            .any(|event| event.event_name == "lyric \"Hola\"-"));
    }
}
