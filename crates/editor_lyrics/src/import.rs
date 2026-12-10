use crate::{distribute_words_across_line, parse_lrc, parse_netease_json, parse_yrc};
use editor_core::document::{LyricPosition, LyricsDocument, LyricsLine, LyricsWord};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncMode {
    #[default]
    Words,
    Phrases,
}

/// Accept a native lyric document, timed YAML, a NetEase response, YRC or LRC without
/// requiring the UI to guess from a file extension.
pub fn import_lyrics(content: &str, mode: SyncMode) -> Result<LyricsDocument, String> {
    let text = content.trim().trim_start_matches('\u{feff}');
    if text.is_empty() {
        return Err("La letra está vacía.".into());
    }
    if text.lines().any(|line| line.starts_with("lines:")) {
        return import_yaml_lyrics(text, mode);
    }
    let mut document = if text.starts_with('{') {
        if let Ok(doc) = serde_json::from_str::<LyricsDocument>(text) {
            doc
        } else {
            parse_netease_json(text).map_err(|e| e.to_string())?
        }
    } else {
        let yrc = parse_yrc(text).map_err(|e| e.to_string())?;
        let lines = if !yrc.is_empty() {
            yrc
        } else {
            parse_lrc(text).map_err(|e| e.to_string())?
        };
        LyricsDocument {
            main: lines,
            ..Default::default()
        }
    };
    if document.main.is_empty() {
        return Err("No se encontraron marcas de tiempo LRC/YRC. Usa [00:01.50]Texto.".into());
    }
    for lines in std::iter::once(&mut document.main)
        .chain(document.translation.iter_mut())
        .chain(document.romanization.iter_mut())
    {
        prepare_lines(lines, mode)?;
    }
    Ok(document)
}

/// Imports timed lyrics in any supported format, or falls back to plain untimed text
/// (creating sequential phrases starting at `start_time`) for interactive bulk editing.
pub fn import_or_plain_lyrics(
    content: &str,
    mode: SyncMode,
    start_time: f32,
) -> Result<LyricsDocument, String> {
    match import_lyrics(content, mode) {
        Ok(doc) => Ok(doc),
        Err(err) => {
            let trimmed = content.trim().trim_start_matches('\u{feff}');
            let plain_lines: Vec<&str> = trimmed
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect();
            if plain_lines.is_empty()
                || trimmed.starts_with('{')
                || trimmed.lines().any(|line| line.starts_with("lines:"))
            {
                return Err(err);
            }
            let base = if start_time.is_finite() {
                start_time.max(0.0)
            } else {
                0.0
            };
            let mut main = Vec::with_capacity(plain_lines.len());
            for (i, line_text) in plain_lines.into_iter().enumerate() {
                let t = base + (i as f32) * 2.5;
                let dur = 2.2;
                let mut line = LyricsLine::new(t, line_text);
                if mode == SyncMode::Phrases {
                    line.words
                        .push(LyricsWord::new(t, dur, line.text.clone()));
                } else {
                    line.words = distribute_words_across_line(&line.text, t, dur);
                }
                main.push(line);
            }
            Ok(LyricsDocument {
                main,
                ..Default::default()
            })
        }
    }
}

#[derive(Deserialize)]
struct YamlLyrics {
    lines: Vec<YamlLine>,
}

#[derive(Deserialize)]
struct YamlLine {
    text: String,
    start_ms: f64,
    end_ms: f64,
    #[serde(default)]
    words: Vec<YamlWord>,
}

#[derive(Deserialize)]
struct YamlWord {
    text: String,
    start_ms: f64,
    position: Option<LyricPosition>,
    scale: Option<f32>,
}

/// Import the timed YAML lyrics schema. Its times are in milliseconds.
pub fn import_yaml_lyrics(content: &str, mode: SyncMode) -> Result<LyricsDocument, String> {
    let yaml: YamlLyrics = serde_saphyr::from_str(content)
        .map_err(|error| format!("No se pudo leer la letra YAML: {error}"))?;
    if yaml.lines.is_empty() {
        return Err("La letra YAML no contiene frases sincronizadas.".into());
    }
    let mut main = yaml
        .lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            convert_yaml_line(line, mode)
                .ok_or_else(|| format!("Tiempos no válidos en la frase {} del YAML.", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    main.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(LyricsDocument { main, ..Default::default() })
}

fn convert_yaml_line(source: YamlLine, mode: SyncMode) -> Option<LyricsLine> {
    let seconds = |millis: f64| (millis / 1000.0) as f32;
    let start = seconds(source.start_ms);
    let duration = seconds(source.end_ms - source.start_ms);
    if !start.is_finite() || !seconds(source.end_ms).is_finite() || start < 0.0 || duration <= 0.0 {
        return None;
    }
    let mut line = LyricsLine::new(start, source.text);
    if mode == SyncMode::Phrases {
        line.words.push(LyricsWord::new(start, duration, line.text.clone()));
    } else if source.words.is_empty() {
        line.words = distribute_words_across_line(&line.text, start, duration);
    } else {
        let ends = source.words.iter().skip(1).map(|word| word.start_ms)
            .chain(std::iter::once(source.end_ms));
        for (word, end) in source.words.iter().zip(ends) {
            if !word.start_ms.is_finite() || word.start_ms < source.start_ms || word.start_ms > end {
                return None;
            }
            let duration = seconds(end - word.start_ms);
            let mut timed = LyricsWord::new(seconds(word.start_ms), duration.max(0.001), word.text.clone());
            timed.position = word.position;
            timed.scale = word.scale;
            line.words.push(timed);
        }
    }
    Some(line)
}

fn prepare_lines(lines: &mut [LyricsLine], mode: SyncMode) -> Result<(), String> {
    if lines.iter().any(|line| {
        !line.time.is_finite()
            || line
                .words
                .iter()
                .any(|w| !w.time.is_finite() || !w.duration.is_finite())
    }) {
        return Err("La letra contiene tiempos no válidos.".into());
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    for i in 0..lines.len() {
        let next_time = lines.get(i + 1).map(|l| l.time);
        let line = &mut lines[i];
        line.time = line.time.max(0.0);
        if mode == SyncMode::Phrases {
            let duration = next_time
                .map(|end| end - line.time)
                .unwrap_or(3.0)
                .max(0.05);
            line.words = vec![LyricsWord::new(line.time, duration, line.text.clone())];
        } else if line.words.is_empty() {
            let duration = next_time
                .map(|end| end - line.time)
                .unwrap_or(3.0)
                .max(0.05);
            line.words = distribute_words_across_line(&line.text, line.time, duration);
        }
        for word in &mut line.words {
            word.time = word.time.max(0.0);
            word.duration = word.duration.max(0.01);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_yaml_uses_word_starts_and_the_explicit_phrase_end() {
        let yaml = r#"
version: "1.0"
metadata:
  duration_ms: 176457
lines:
  - text: Primera prueba.
    words:
      - text: "Primera "
        start_ms: 290
        position: {x: 320, y: 240}
        scale: 1.5
      - text: prueba.
        start_ms: 536
    start_ms: 290
    end_ms: 3840
  - text: "Otra prueba: dos."
    start_ms: 3840
    end_ms: 9010
plain: |
  Primera prueba.
  Otra prueba: dos.
"#;
        let lyrics = import_lyrics(yaml, SyncMode::Words).unwrap();
        let words = &lyrics.main[0].words;
        assert_eq!(words[0].text, "Primera ");
        assert_eq!(words[0].time, 0.290);
        assert_eq!(words[0].duration, 0.246);
        assert_eq!(words[0].position, Some(LyricPosition { x: 320.0, y: 240.0 }));
        assert_eq!(words[0].scale, Some(1.5));
        assert_eq!(words[1].time, 0.536);
        assert_eq!(words[1].duration, 3.304);
        assert!((crate::edit::line_end(&lyrics.main[1]) - 9.010).abs() < 0.000_01);

        let phrases = import_yaml_lyrics(yaml, SyncMode::Phrases).unwrap();
        assert_eq!(phrases.main[0].words, [LyricsWord::new(0.290, 3.550, "Primera prueba.")]);
        assert_eq!(phrases.main[1].words[0].duration, 5.170);
        assert!(import_yaml_lyrics(&yaml.replace("start_ms: 536", "start_ms: 100"), SyncMode::Words).is_err());
    }

    #[test]
    fn imports_phrase_mode_without_losing_translation_and_romanization() {
        let json = r#"{"lrc":{"lyric":"[00:01.00]Hola mundo\n[00:04.00]Adiós"},"tlyric":{"lyric":"[00:01.00]Hello world"},"romalrc":{"lyric":"[00:01.00]Hola mundo"}}"#;
        let doc = import_lyrics(json, SyncMode::Phrases).unwrap();
        assert_eq!(doc.main[0].words.len(), 1);
        assert_eq!(doc.main[0].words[0].duration, 3.0);
        assert!(doc.translation.is_some());
        assert!(doc.romanization.is_some());
    }

    #[test]
    fn rejects_unrecognized_or_empty_inputs_instead_of_clearing_lyrics() {
        assert!(import_lyrics("plain text", SyncMode::Words).is_err());
        assert!(import_lyrics("{\"lrc\":{\"lyric\":\"invalid\"}}", SyncMode::Words).is_err());
    }
}
